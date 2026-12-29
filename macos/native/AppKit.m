// AppKit 在主线程中维护窗口。投递的事件只有数值副本，不能在代理回调中重入 Rust 控制器。
#import "Surface.h"
#import <Carbon/Carbon.h>
#import <sys/file.h>
#import <sys/stat.h>
#import <fcntl.h>
#import <unistd.h>

bool CRTesting;
static BOOL loginLaunch;
void *CRMainWindow;
static void *capture;
static NSMutableDictionary<NSValue *, id> *handles;
static NSMutableArray<NSValue *> *pending;
static NSStatusItem *statusItem;
// 只在菜单栏专项验收中从后台启动，覆盖首次展开和最后一个普通窗口关闭时的 Dock 切换。
static BOOL testingShell;
static id outsideObserver;
static NSString *lockName;
static int instanceLock = -1;
static NSUInteger lastFlags;
static BOOL polling;
// 按下时保存修饰键，避免主线程绘图期间用户已经松键，导致复制被误判为取色。
static uint32_t crEventModifiers;
// 切换应用是异步的。通过主窗口和第一响应者维护当前编辑目标，在真正失焦时立即清除。
// 有些面板只收到应用激活通知，没有重复的窗口通知。控制器只根据最新状态更新预览。
static __weak NSWindow *requestedWindow;
static NSWindow *CRKeyboardWindow(void) {
    NSWindow *p = NSApp.keyWindow;
    if (p && p.visible && !p.miniaturized) return p;
    p = requestedWindow;
    return p.visible && !p.miniaturized ? p : nil;
}
static void CRActivate(NSWindow *p) {
    if (!p.canBecomeKeyWindow) return;
    NSWindow *previous = CRKeyboardWindow();
    requestedWindow = p;
    if (!NSApp.active) [NSApp activate];
    [p makeMainWindow];
    [p makeKeyAndOrderFront:nil];
    if (!p.keyWindow) [p makeKeyWindow];
    if (previous && previous != p) cr_send(CRHandle(previous), CRInactive, 0, (intptr_t)CRHandle(p));
    cr_send(CRHandle(p), CRActive, 0, 0);
}
// 录制线程只读取控制条的可见性，不跨线程访问 NSWindow 或等待主线程结束录制。
static NSMutableSet<NSValue *> *visibleWindows;
static void RememberVisible(NSWindow *window) {
    NSValue *key = [NSValue valueWithPointer:(__bridge void *)window];
    @synchronized(visibleWindows) {
        if (window.visible && !window.miniaturized) [visibleWindows addObject:key];
        else
            [visibleWindows removeObject:key];
    }
}

@interface CRClock : NSObject
@property uintptr_t owner;
@property size_t ident;
@property double next, period;
@end
@implementation CRClock
@end
static NSMutableArray<CRClock *> *clocks;

@interface CRPanel : NSPanel <NSWindowDelegate>
@property int kind;
@property uint32_t styleBits;
@property BOOL taskbar;
@property BOOL maximized;
@property NSRect restore;
@end

void *CRHandle(id obj) {
    return (__bridge void *)obj;
}
static NSValue *Tag(void *h) {
    return [NSValue valueWithPointer:h];
}
id CRObject(void *h) {
    return h ? handles[Tag(h)] : nil;
}
void CRRemember(id obj) {
    handles[Tag(CRHandle(obj))] = obj;
}
NSWindow *CRWindowForHandle(void *h) {
    id obj = CRObject(h);
    if ([obj isKindOfClass:NSWindow.class]) return obj;
    if ([obj isKindOfClass:NSView.class]) return [(NSView *)obj window];
    return nil;
}
static CREvent Data(NSValue *v) {
    CREvent e = {0};
    [v getValue:&e size:sizeof(e)];
    return e;
}
static void Wake(void) {
    if (!polling) return;
    NSEvent *wake = [NSEvent otherEventWithType:NSEventTypeApplicationDefined
                                       location:NSZeroPoint
                                  modifierFlags:0
                                      timestamp:0
                                   windowNumber:0
                                        context:nil
                                        subtype:0
                                          data1:0
                                          data2:0];
    [NSApp postEvent:wake atStart:YES];
}
void CRQueue(CREvent e) {
    if (!NSThread.isMainThread) {
        dispatch_async(dispatch_get_main_queue(), ^{
            CRQueue(e);
        });
        return;
    }
    if (e.h && !CRObject((void *)e.h)) return;
    if (e.kind == CRMouseMove || e.kind == CROver || e.kind == CRRedraw || e.kind == CREdited) {
        CREvent last = Data(pending.lastObject);
        if (last.h == e.h && last.kind == e.kind && last.key == e.key) [pending removeLastObject];
    }
    [pending addObject:[NSValue value:&e withObjCType:@encode(CREvent)]];
    Wake();
}
void cr_send(void *h, uint32_t kind, size_t key, intptr_t detail) {
    CRQueue((CREvent){(uintptr_t)h, kind, key, detail});
}
bool cr_pop(void *h, uint32_t kind, CREvent *out) {
    for (NSUInteger i = 0; i < pending.count; i++) {
        CREvent event = Data(pending[i]);
        if ((!h || event.h == (uintptr_t)h) && (!kind || event.kind == kind)) {
            *out = event;
            if (!kind) crEventModifiers = event.flags;
            [pending removeObjectAtIndex:i];
            return true;
        }
    }
    return false;
}
void CRForget(void *h) {
    if (!h) return;
    [handles removeObjectForKey:Tag(h)];
    @synchronized(visibleWindows) {
        [visibleWindows removeObject:Tag(h)];
    }
    if (capture == h) capture = NULL;
    for (NSInteger i = (NSInteger)pending.count - 1; i >= 0; --i)
        if (Data(pending[i]).h == (uintptr_t)h) [pending removeObjectAtIndex:i];
    for (CRClock *c in clocks.copy)
        if (c.owner == (uintptr_t)h) [clocks removeObject:c];
}
bool cr_timer(void *h, size_t ident, uint32_t ms) {
    if (!CRObject(h)) return false;
    for (CRClock *c in clocks) {
        if (c.owner == (uintptr_t)h && c.ident == ident) {
            [clocks removeObject:c];
            break;
        }
    }
    if (ms) {
        CRClock *c = [CRClock new];
        c.owner = (uintptr_t)h;
        c.ident = ident;
        c.period = ms / 1000.;
        c.next = CACurrentMediaTime() + c.period;
        [clocks addObject:c];
    }
    return true;
}
// 只在鼠标位于稀疏挂架的内部时检查透明像素，维持下层应用的可点击区域。
static double CheckHitRegions(void) {
    double delay = 30;
    for (id obj in handles.objectEnumerator) {
        if (![obj isKindOfClass:CRPanel.class]) continue;
        CRPanel *panel = obj;
        if (!panel.visible || panel.kind != 0 || panel.styleBits & 32) continue;
        CRSurface *view = (CRSurface *)panel.contentView;
        BOOL skip = NO;
        if (view.skipHoles && capture != CRHandle(panel) && view.imageWidth > 0 && !NSEvent.pressedMouseButtons) {
            NSPoint pt = [view convertPoint:panel.mouseLocationOutsideOfEventStream fromView:nil];
            if (NSPointInRect(pt, view.bounds)) {
                delay = MIN(delay, 0.025);
                CGFloat k = panel.backingScaleFactor;
                size_t n = (size_t)(pt.y * k) * view.imageWidth + (size_t)(pt.x * k);
                if (n < view.pixels.length / 4) skip = (((const uint32_t *)view.pixels.bytes)[n] >> 24) == 0;
            }
        }
        if (panel.ignoresMouseEvents != skip) panel.ignoresMouseEvents = skip;
    }
    return delay;
}
bool cr_event(CREvent *out, double wait) {
    double end = CACurrentMediaTime() + MAX(0, wait);
    do {
        @autoreleasepool {
            if (cr_pop(NULL, 0, out)) return true;
            double now = CACurrentMediaTime(), limit = end;
            for (CRClock *c in clocks) {
                if (c.next <= now) {
                    cr_send((void *)c.owner, CRTimer, c.ident, 0);
                    c.next = now + c.period;
                }
                limit = MIN(limit, c.next);
            }
            CRCheckClipboard();
            limit = MIN(limit, now + CheckHitRegions());
            if (cr_pop(NULL, 0, out)) return true;
            polling = YES;
            NSEvent *ev = [NSApp nextEventMatchingMask:NSEventMaskAny
                                             untilDate:[NSDate dateWithTimeIntervalSinceNow:MAX(0, limit - now)]
                                                inMode:NSDefaultRunLoopMode
                                               dequeue:YES];
            polling = NO;
            if (ev && ev.type != NSEventTypeApplicationDefined) [NSApp sendEvent:ev];
            [NSApp updateWindows];
            if (cr_pop(NULL, 0, out)) return true;
        }
    } while (CACurrentMediaTime() < end);
    return false;
}
void cr_pump_done(void) {
    crEventModifiers = 0;
    CRDrainMenuPool();
}
bool CRCallOnMainAndWait(dispatch_semaphore_t signal, double seconds) {
    if (!NSThread.isMainThread)
        return !dispatch_semaphore_wait(signal, dispatch_time(DISPATCH_TIME_NOW, (int64_t)(seconds * NSEC_PER_SEC)));
    double limit = CACurrentMediaTime() + seconds;
    while (dispatch_semaphore_wait(signal, DISPATCH_TIME_NOW)) {
        if (CACurrentMediaTime() > limit) return false;
        [NSRunLoop.currentRunLoop runMode:NSDefaultRunLoopMode beforeDate:[NSDate dateWithTimeIntervalSinceNow:.008]];
    }
    return true;
}

// 互斥锁仅在本机个人资料目录有效，二次启动通过所有者可写的文件传递受限命令编号。
int32_t cr_singleton(const char *root, size_t action) {
    @autoreleasepool {
        NSString *path = [CRString(root) stringByAppendingPathComponent:@".app-lock"];
        int fd = open(path.fileSystemRepresentation, O_RDWR | O_CREAT | O_CLOEXEC | O_NOFOLLOW, 0600);
        if (fd < 0) return -1;
        struct stat info = {0};
        if (fstat(fd, &info) || !S_ISREG(info.st_mode) || info.st_uid != geteuid() || info.st_nlink != 1) {
            close(fd);
            return -1;
        }
        lockName = [NSString stringWithFormat:@"org.clothesrack.open.%llu", (unsigned long long)info.st_ino];
        if (!flock(fd, LOCK_EX | LOCK_NB)) {
            instanceLock = fd;
            uint32_t empty = 0;
            if (pwrite(fd, &empty, sizeof(empty), 0) != sizeof(empty)) {
                close(fd);
                return -1;
            }
            return 1;
        }
        if (errno != EWOULDBLOCK) {
            close(fd);
            return -1;
        }
        uint32_t command = action < 16 ? (uint32_t)action + 1 : 1;
        ssize_t n = pwrite(fd, &command, sizeof(command), 0);
        close(fd);
        if (n != sizeof(command)) return -1;
        [NSDistributedNotificationCenter.defaultCenter postNotificationName:lockName
                                                                     object:nil
                                                                   userInfo:nil
                                                         deliverImmediately:YES];
        return 0;
    }
}
@interface CRDelegate : NSObject <NSApplicationDelegate>
@end
@implementation CRDelegate
- (void)applicationDidFinishLaunching:(NSNotification *)notification {
    // 登录项由系统打开应用，命令行不会带 --background。读取本次启动事件，不能单凭注册状态推断。
    NSAppleEventDescriptor *launch = NSAppleEventManager.sharedAppleEventManager.currentAppleEvent;
    loginLaunch = launch.eventID == kAEOpenApplication &&
                  [launch paramDescriptorForKeyword:keyAEPropData].enumCodeValue == keyAELaunchedAsLogInItem;
}
- (NSApplicationTerminateReply)applicationShouldTerminate:(NSApplication *)app {
    cr_send(CRMainWindow, CRQuit, 0, 0);
    return NSTerminateCancel;
}
- (BOOL)applicationShouldHandleReopen:(NSApplication *)sender hasVisibleWindows:(BOOL)has {
    cr_send(CRMainWindow, 0x800c, 0, 0);
    return NO;
}
- (void)reopen:(NSNotification *)n {
    uint32_t cmd = 0, empty = 0;
    if (instanceLock >= 0 && pread(instanceLock, &cmd, sizeof(cmd), 0) == sizeof(cmd) && cmd >= 1 && cmd <= 16 &&
        pwrite(instanceLock, &empty, sizeof(empty), 0) == sizeof(empty))
        cr_send(CRMainWindow, CRToggle, cmd - 1, 0);
}
- (void)applicationDidChangeScreenParameters:(NSNotification *)note {
    for (id obj in handles.allValues) {
        if (![obj isKindOfClass:CRPanel.class]) continue;
        CRPanel *panel = obj;
        cr_send(CRHandle(obj), panel.kind ? CRRedraw : CRDisplay, panel.kind ? 0x1a : 0x7e, 0);
    }
}
- (void)applicationDidBecomeActive:(NSNotification *)n {
    NSWindow *p = requestedWindow;
    if (p.visible && !p.miniaturized) {
        [p makeKeyWindow];
        cr_send(CRHandle(p), CRActive, 0, 0);
    }
}
- (void)applicationDidResignActive:(NSNotification *)note {
    NSWindow *lost = requestedWindow;
    requestedWindow = nil;
    if (lost) cr_send(CRHandle(lost), CRInactive, 0, 0);
    if (capture) {
        cr_send(capture, CRCancel, 0, 0);
        capture = NULL;
    }
}
- (void)statusAction:(id)sender {
    NSEvent *e = NSApp.currentEvent;
    uint32_t button = (e.type == NSEventTypeRightMouseUp || e.modifierFlags & NSEventModifierFlagControl) ? CRRightUp
                      : e.type == NSEventTypeOtherMouseUp                                                 ? CRMiddleUp
                                                                                                          : CRUp;
    cr_send(CRMainWindow, CRTray, 0, button);
}
@end
static CRDelegate *receiver;

static void CRMenuCommand(NSMenu *menu, NSString *title, SEL action, NSString *key) {
    [menu addItemWithTitle:title action:action keyEquivalent:key];
}
static void InstallMenu(void) {
    NSMenu *bar = [NSMenu new];
    NSMenuItem *app = [bar addItemWithTitle:@"" action:NULL keyEquivalent:@""];
    NSMenu *about = [[NSMenu alloc] initWithTitle:@"晾衣架"];
    CRMenuCommand(about, @"关于晾衣架", @selector(orderFrontStandardAboutPanel:), @"");
    [about addItem:NSMenuItem.separatorItem];
    CRMenuCommand(about, @"隐藏晾衣架", @selector(hide:), @"");
    CRMenuCommand(about, @"退出晾衣架", @selector(terminate:), @"q");
    app.submenu = about;
    NSMenu *edit = [[NSMenu alloc] initWithTitle:@"编辑"];
    CRMenuCommand(edit, @"撤销", @selector(undo:), @"z");
    CRMenuCommand(edit, @"重做", @selector(redo:), @"Z");
    [edit addItem:NSMenuItem.separatorItem];
    CRMenuCommand(edit, @"剪切", @selector(cut:), @"x");
    CRMenuCommand(edit, @"拷贝", @selector(copy:), @"c");
    CRMenuCommand(edit, @"粘贴", @selector(paste:), @"v");
    CRMenuCommand(edit, @"全选", @selector(selectAll:), @"a");
    [bar addItemWithTitle:@"编辑" action:NULL keyEquivalent:@""].submenu = edit;
    NSApp.mainMenu = bar;
}
static void InstallKeys(void);
bool cr_login_launch(void) {
    return loginLaunch;
}
bool cr_start(bool verify) {
    if (!NSThread.isMainThread) return false;
    CRDrainMenuPool();
    CRTesting = verify;
    testingShell = verify && [NSProcessInfo.processInfo.arguments containsObject:@"--shell-test"];
    [NSApplication sharedApplication];
    [NSApp setActivationPolicy:verify && !testingShell ? NSApplicationActivationPolicyRegular
                                                       : NSApplicationActivationPolicyAccessory];
    receiver = [CRDelegate new];
    NSApp.delegate = receiver;
    pending = [NSMutableArray array];
    clocks = [NSMutableArray array];
    handles = [NSMutableDictionary dictionary];
    visibleWindows = [NSMutableSet set];
    if (lockName)
        [NSDistributedNotificationCenter.defaultCenter addObserver:receiver
                                                          selector:@selector(reopen:)
                                                              name:lockName
                                                            object:nil];
    if (!verify) InstallKeys();
    InstallMenu();
    [NSApp finishLaunching];
    return true;
}
bool cr_status(void *h, bool add) {
    if (statusItem) {
        [NSStatusBar.systemStatusBar removeStatusItem:statusItem];
        statusItem = nil;
    }
    if (!add || (CRTesting && !testingShell)) return true;
    statusItem = [NSStatusBar.systemStatusBar statusItemWithLength:NSSquareStatusItemLength];
    NSImage *image = [NSImage imageWithSystemSymbolName:@"hanger" accessibilityDescription:@"晾衣架"];
    if (!image) image = [NSImage imageWithSystemSymbolName:@"photo.on.rectangle" accessibilityDescription:@"晾衣架"];
    image.template = YES;
    NSStatusBarButton *button = statusItem.button;
    button.image = image;
    button.toolTip = @"晾衣架  ·  单击展开，右键打开菜单";
    [button sendActionOn:NSEventMaskLeftMouseUp | NSEventMaskRightMouseUp | NSEventMaskOtherMouseUp];
    button.target = receiver;
    button.action = @selector(statusAction:);
    return button != nil && image != nil && CRMainWindow == h;
}
bool cr_verify_status(bool click, bool regular) {
    if (!testingShell || !statusItem || !statusItem.button.image || statusItem.button.target != receiver ||
        statusItem.button.action != @selector(statusAction:))
        return false;
    NSApplicationActivationPolicy policy =
        regular ? NSApplicationActivationPolicyRegular : NSApplicationActivationPolicyAccessory;
    if (NSApp.activationPolicy != policy) return false;
    if (click) [statusItem.button performClick:nil];
    return true;
}
void cr_shot(void *h, bool on) {
    if (outsideObserver) {
        [NSEvent removeMonitor:outsideObserver];
        outsideObserver = nil;
    }
    if (!on || CRTesting) return;
    outsideObserver =
        [NSEvent addGlobalMonitorForEventsMatchingMask:NSEventMaskLeftMouseDown | NSEventMaskRightMouseDown |
                                                       NSEventMaskOtherMouseDown
                                               handler:^(NSEvent *e) {
                                                   cr_send(h, CRShotOutside, 0, 0);
                                               }];
}

// 键位使用物理位置，汉字输入交给原生文本框。Command 对应已有快捷键的主修饰键。
static const uint8_t keyTable[128] = {
    'A', 'S', 'D', 'F', 'H', 'G', 'Z', 'X', 'C', 'V', 0,   'B', 'Q', 'W', 'E', 'R', 'Y', 'T', '1', '2', '3', '4',
    '6', '5', 187, '9', '7', 189, '8', '0', 221, 'O', 'U', 219, 'I', 'P', 13,  'L', 'J', 222, 'K', 186, 220, 188,
    191, 'N', 'M', 190, 9,   32,  192, 8,   0,   27,  17,  17,  16,  20,  18,  91,  16,  18,  91,  0,   128, 110,
    0,   106, 0,   107, 0,   12,  0,   0,   0,   111, 13,  0,   109, 129, 130, 187, 96,  97,  98,  99,  100, 101,
    102, 103, 131, 104, 105, 0,   0,   0,   116, 117, 118, 114, 119, 120, 0,   122, 0,   124, 127, 125, 0,   121,
    0,   123, 0,   126, 45,  36,  33,  46,  115, 35,  113, 34,  112, 37,  39,  40,  38,  0};
uint32_t CRVirtualKey(unsigned short code) {
    return code < 128 ? keyTable[code] : 0;
}
static int Physical(uint32_t key) {
    for (int i = 0; i < 128; i++)
        if (keyTable[i] == key && key) return i;
    return -1;
}
static uint32_t keyError;
@interface CRBinding : NSObject
@property EventHotKeyRef ref;
@property uintptr_t owner;
@property int ident;
@property uint32_t detail;
@end
@implementation CRBinding
- (void)dealloc {
    if (_ref) UnregisterEventHotKey(_ref);
}
@end
static NSMutableDictionary<NSNumber *, CRBinding *> *bindings;
static OSStatus HotKey(EventHandlerCallRef next, EventRef event, void *ctx) {
    EventHotKeyID key = {0};
    if (GetEventParameter(event, kEventParamDirectObject, typeEventHotKeyID, NULL, sizeof(key), NULL, &key) != noErr ||
        key.signature != 0x4352414B)
        return eventNotHandledErr;
    CRBinding *b = bindings[@(key.id)];
    if (!b) return eventNotHandledErr;
    if (!CRReceiveKey(b.detail) && !NSApp.modalWindow) cr_send((void *)b.owner, CRHotkey, b.ident, b.detail);
    return noErr;
}
static void InstallKeys(void) {
    bindings = [NSMutableDictionary dictionary];
    EventTypeSpec spec = {kEventClassKeyboard, kEventHotKeyPressed};
    OSStatus result = InstallApplicationEventHandler(HotKey, 1, &spec, NULL, NULL);
    if (result != noErr) keyError = (uint32_t)result;
}
bool cr_key(void *h, int32_t ident, uint32_t flags, uint32_t key) {
    if (CRTesting) return true;
    static uint32_t counter;
    for (NSNumber *i in bindings.allKeys) {
        CRBinding *old = bindings[i];
        if (old.owner == (uintptr_t)h && old.ident == ident) {
            if (old.ref) {
                UnregisterEventHotKey(old.ref);
                old.ref = NULL;
            }
            [bindings removeObjectForKey:i];
        }
    }
    if (!key) return true;
    int code = Physical(key);
    if (code < 0) {
        keyError = 87;
        return false;
    }
    UInt32 mods = ((flags & 2) ? cmdKey : 0) | ((flags & 1) ? optionKey : 0) | ((flags & 4) ? shiftKey : 0) |
                  ((flags & 8) ? controlKey : 0);
    EventHotKeyID token = {0x4352414B, ++counter};
    EventHotKeyRef ref = NULL;
    OSStatus rc = RegisterEventHotKey(code, mods, token, GetApplicationEventTarget(), 0, &ref);
    keyError = (uint32_t)rc;
    if (rc != noErr || !ref) return false;
    CRBinding *b = [CRBinding new];
    b.ref = ref;
    b.owner = (uintptr_t)h;
    b.ident = ident;
    b.detail = (flags & 15) | (key << 16);
    bindings[@(counter)] = b;
    return true;
}
// 通过窗口的真实 keyDown 路径验证 C 键，只允许验收进程在本应用画布上调用。
bool cr_verify_color_key(void *h, bool shift) {
    NSWindow *panel = CRWindowForHandle(h);
    if (!CRTesting || !panel || !panel.visible || ![panel.contentView isKindOfClass:CRSurface.class]) return false;
    NSEvent *event = [NSEvent keyEventWithType:NSEventTypeKeyDown
                                      location:NSZeroPoint
                                 modifierFlags:shift ? NSEventModifierFlagShift : 0
                                     timestamp:NSProcessInfo.processInfo.systemUptime
                                  windowNumber:panel.windowNumber
                                       context:nil
                                    characters:shift ? @"C" : @"c"
                   charactersIgnoringModifiers:@"c"
                                     isARepeat:NO
                                       keyCode:8];
    [panel.contentView keyDown:event];
    return event != nil;
}
bool cr_verify_key(void *h, size_t key, bool command) {
    id obj = CRObject(h);
    if (!CRTesting || ![obj isKindOfClass:NSTextView.class]) return false;
    if (key == 13 && !command) [obj insertNewline:nil];
    else
        CRQueue((CREvent){(uintptr_t)h, CRKeyDown, key, 1, 0, 0, command ? 17u : 16u});
    return true;
}
bool cr_state(int32_t key) {
    if (NSThread.isMainThread && (crEventModifiers & 16)) {
        if (key == 17) return crEventModifiers & 1;
        if (key == 16) return (crEventModifiers & 2) != 0;
        if (key == 18) return (crEventModifiers & 4) != 0;
        if (key == 91 || key == 92) return (crEventModifiers & 8) != 0;
    }
    if (CRTesting) return false;
    CGEventSourceStateID state = kCGEventSourceStateCombinedSessionState;
    switch (key) {
        case 1:
            return CGEventSourceButtonState(state, kCGMouseButtonLeft);
        case 2:
            return CGEventSourceButtonState(state, kCGMouseButtonRight);
        case 4:
            return CGEventSourceButtonState(state, kCGMouseButtonCenter);
        case 16:
            return (CGEventSourceFlagsState(state) & kCGEventFlagMaskShift) != 0;
        case 17:
            return (CGEventSourceFlagsState(state) & kCGEventFlagMaskCommand) != 0;
        case 18:
            return (CGEventSourceFlagsState(state) & kCGEventFlagMaskAlternate) != 0;
        case 91:
        case 92:
            return (CGEventSourceFlagsState(state) & kCGEventFlagMaskControl) != 0;
        default: {
            int code = Physical(key);
            return code >= 0 && CGEventSourceKeyState(state, code);
        }
    }
}
void CRKeyEvent(id target, NSEvent *event, uint32_t kind) {
    uint32_t key = CRVirtualKey(event.keyCode);
    if (!key) return;
    NSEventModifierFlags mods = event.modifierFlags;
    uint32_t flags = 16u | ((mods & NSEventModifierFlagCommand) ? 1u : 0) |
                     ((mods & NSEventModifierFlagShift) ? 2u : 0) | ((mods & NSEventModifierFlagOption) ? 4u : 0) |
                     ((mods & NSEventModifierFlagControl) ? 8u : 0);
    CRQueue((CREvent){(uintptr_t)CRHandle(target), kind, key, event.isARepeat ? (1u << 30) : 0, 0, 0, flags});
}
static intptr_t Pack(int x, int y) {
    return (uint16_t)x | ((uint32_t)(uint16_t)y << 16);
}

@implementation CRSurface
- (BOOL)isFlipped {
    return YES;
}
- (BOOL)acceptsFirstMouse:(NSEvent *)event {
    return YES;
}
- (BOOL)acceptsFirstResponder {
    return YES;
}
- (void)updateTrackingAreas {
    [super updateTrackingAreas];
    if (self.tracking) [self removeTrackingArea:self.tracking];
    self.tracking = [[NSTrackingArea alloc]
        initWithRect:NSZeroRect
             options:NSTrackingMouseEnteredAndExited | NSTrackingMouseMoved | NSTrackingActiveAlways |
                     NSTrackingInVisibleRect | NSTrackingEnabledDuringMouseDrag
               owner:self
            userInfo:nil];
    [self addTrackingArea:self.tracking];
}
- (void)drawRect:(NSRect)dirty {
    if (!self.pixels || self.imageWidth <= 0) return;
    CGImageRef image =
        CRCreateImage(self.pixels.bytes, self.imageWidth, (int)(self.pixels.length / (self.imageWidth * 4)));
    if (!image) return;
    CGContextRef c = NSGraphicsContext.currentContext.CGContext;
    CGContextSaveGState(c);
    CGContextTranslateCTM(c, 0, self.bounds.size.height);
    CGContextScaleCTM(c, 1, -1);
    CGContextSetBlendMode(c, kCGBlendModeCopy);
    CGContextDrawImage(c, self.bounds, image);
    CGContextRestoreGState(c);
    CGImageRelease(image);
}
- (void)mouse:(NSEvent *)e kind:(uint32_t)kind {
    CRPanel *p = (CRPanel *)self.window;
    if (!p) return;
    NSPoint pt = [self convertPoint:e.locationInWindow fromView:nil];
    int x = (int)floor(pt.x * p.backingScaleFactor), y = (int)floor(pt.y * p.backingScaleFactor);
    CRRect pos = CRPixelRect([p convertRectToScreen:(NSRect){e.locationInWindow, NSZeroSize}]);
    uintptr_t flags = (NSEvent.pressedMouseButtons & 3) | ((e.modifierFlags & NSEventModifierFlagCommand) ? 8 : 0) |
                      ((e.modifierFlags & NSEventModifierFlagShift) ? 4 : 0);
    if (kind == CRWheel) {
        CGFloat delta = e.scrollingDeltaY != 0 ? e.scrollingDeltaY : e.scrollingDeltaX;
        if (!delta) return;
        if (e.hasPreciseScrollingDeltas) {
            self.wheel += delta;
            if (fabs(self.wheel) < 12) return;
            self.wheel = 0;
        }
        flags |= (uint32_t)(uint16_t)(delta > 0 ? 120 : -120) << 16;
        if (p.kind == 1) {
            x = pos.x;
            y = pos.y;
        }
    }
    if ((kind == CRDown || kind == CRDouble || kind == CRRightDown) && p.canBecomeKeyWindow) {
        if (!p.keyWindow) CRActivate(p);
        // 随手记的标题栏和缩放边缘不应接管编辑器焦点，更不能破坏已选的正文。
        if (p.kind != 2) [p makeFirstResponder:self];
    }
    if (e.type == NSEventTypeLeftMouseDragged || e.type == NSEventTypeRightMouseDragged) CRListenDrag(self, e);
    CRQueue((CREvent){(uintptr_t)CRHandle(p), kind, flags, Pack(x, y), pos.x, pos.y});
}
- (void)mouseDown:(NSEvent *)e {
    [self mouse:e kind:e.clickCount == 2 ? CRDouble : CRDown];
}
- (void)mouseUp:(NSEvent *)e {
    [self mouse:e kind:CRUp];
}
- (void)mouseDragged:(NSEvent *)e {
    [self mouse:e kind:CRMouseMove];
}
- (void)mouseMoved:(NSEvent *)e {
    [self mouse:e kind:CRMouseMove];
}
- (void)mouseEntered:(NSEvent *)e {
    [self mouse:e kind:CRMouseMove];
}
- (void)mouseExited:(NSEvent *)e {
    [self mouse:e kind:CRLeave];
}
- (void)rightMouseDown:(NSEvent *)e {
    [self mouse:e kind:CRRightDown];
}
- (void)rightMouseUp:(NSEvent *)e {
    [self mouse:e kind:CRRightUp];
}
- (void)rightMouseDragged:(NSEvent *)e {
    [self mouse:e kind:CRMouseMove];
}
- (void)otherMouseDown:(NSEvent *)e {
    [self mouse:e kind:CRMiddleDown];
}
- (void)otherMouseUp:(NSEvent *)e {
    [self mouse:e kind:CRMiddleUp];
}
- (void)scrollWheel:(NSEvent *)e {
    [self mouse:e kind:CRWheel];
}
- (void)keyDown:(NSEvent *)e {
    CRKeyEvent(self.window, e, CRKeyDown);
}
- (void)keyUp:(NSEvent *)e {
    CRKeyEvent(self.window, e, CRKeyUp);
}
- (BOOL)performKeyEquivalent:(NSEvent *)e {
    if (self.window.firstResponder == self && e.type == NSEventTypeKeyDown &&
        e.modifierFlags & NSEventModifierFlagCommand) {
        uint32_t key = CRVirtualKey(e.keyCode);
        if (key == 'Q') return NO;
        if (key == 'W') {
            [self.window performClose:nil];
            return YES;
        }
        [self keyDown:e];
        return YES;
    }
    return [super performKeyEquivalent:e];
}
- (void)flagsChanged:(NSEvent *)e {
    NSUInteger changed = lastFlags ^ e.modifierFlags;
    lastFlags = e.modifierFlags;
    if (changed & NSEventModifierFlagOption)
        cr_send(CRHandle(self.window), lastFlags & NSEventModifierFlagOption ? 0x104 : 0x105, 18, 0);
    if (changed & NSEventModifierFlagShift)
        cr_send(CRHandle(self.window), lastFlags & NSEventModifierFlagShift ? CRKeyDown : CRKeyUp, 16, 0);
}
@end

@implementation CRPanel
- (BOOL)canBecomeKeyWindow {
    return !(self.styleBits & 0x08000000);
}
- (BOOL)canBecomeMainWindow {
    return self.canBecomeKeyWindow;
}
- (BOOL)windowShouldClose:(NSWindow *)sender {
    cr_send(CRHandle(self), self.kind ? CRClose : CRShut, 0, 0);
    return NO;
}
- (void)performClose:(id)sender {
    [self windowShouldClose:self];
}
- (void)windowDidResignKey:(NSNotification *)n {
    if (requestedWindow == self) requestedWindow = nil;
    cr_send(CRHandle(self), CRInactive, 0, (intptr_t)CRHandle(NSApp.keyWindow));
}
- (void)windowDidBecomeKey:(NSNotification *)n {
    requestedWindow = self;
    cr_send(CRHandle(self), CRActive, 0, 0);
}
- (void)windowDidResize:(NSNotification *)n {
    if (self.kind != 1) return;
    self.maximized = self.zoomed;
    if (!self.maximized) self.restore = self.frame;
    cr_send(CRHandle(self), CRRedraw, 5, 0);
}
- (void)windowDidMove:(NSNotification *)n {
    if (self.kind == 1 && !self.zoomed) self.restore = self.frame;
}
- (void)windowDidChangeBackingProperties:(NSNotification *)n {
    if (self.kind) cr_send(CRHandle(self), CRRedraw, 0x2e0, 0);
}
- (void)windowWillMiniaturize:(NSNotification *)n {
    // 动画开始先让出焦点，完成前不能把面板标记为已收起，否则快速还原会丢失完成通知。
    if (requestedWindow == self) requestedWindow = nil;
    cr_send(CRHandle(self), CRInactive, 0, 0);
}
- (void)windowDidMiniaturize:(NSNotification *)n {
    RememberVisible(self);
    cr_send(CRHandle(self), CRSize, self.miniaturized, 0);
}
- (void)windowDidDeminiaturize:(NSNotification *)n {
    RememberVisible(self);
    cr_send(CRHandle(self), CRSize, 0, 0);
    if (self.keyWindow) cr_send(CRHandle(self), CRActive, 0, 0);
}
- (NSRect)constrainFrameRect:(NSRect)frame toScreen:(NSScreen *)screen {
    return self.kind == 1 ? [super constrainFrameRect:frame toScreen:screen] : frame;
}
@end
static void UpdateDock(void) {
    BOOL active = CRTesting && !testingShell;
    for (id item in handles.objectEnumerator) {
        if (![item isKindOfClass:CRPanel.class]) continue;
        CRPanel *p = item;
        if ((p.taskbar || p.kind == 1) && (p.visible || p.miniaturized)) {
            active = YES;
            break;
        }
    }
    NSApplicationActivationPolicy policy =
        active ? NSApplicationActivationPolicyRegular : NSApplicationActivationPolicyAccessory;
    if (NSApp.activationPolicy != policy) [NSApp setActivationPolicy:policy];
}
static void ApplyStyle(CRPanel *p) {
    if (!p) return;
    BOOL top = (p.styleBits & 8) != 0;
    p.ignoresMouseEvents = (p.styleBits & 32) != 0;
    p.level = top ? NSStatusWindowLevel + 1 : NSNormalWindowLevel;
    NSWindowCollectionBehavior behavior =
        top ? NSWindowCollectionBehaviorCanJoinAllSpaces | NSWindowCollectionBehaviorFullScreenAuxiliary
            : NSWindowCollectionBehaviorMoveToActiveSpace;
    if (p.kind != 1 && !p.taskbar) behavior |= NSWindowCollectionBehaviorIgnoresCycle;
    if (behavior != p.collectionBehavior) p.collectionBehavior = behavior;
}
void *cr_window(const char *label, CRRect r, uint32_t style, int32_t kind) {
    if (!NSThread.isMainThread || r.w <= 0 || r.h <= 0) return NULL;
    NSUInteger mask = kind == 1 ? NSWindowStyleMaskTitled | NSWindowStyleMaskClosable |
                                      NSWindowStyleMaskMiniaturizable | NSWindowStyleMaskResizable
                                : NSWindowStyleMaskBorderless;
    if (!CRMainWindow && !kind) mask |= NSWindowStyleMaskMiniaturizable;
    if (style & 0x08000000) mask |= NSWindowStyleMaskNonactivatingPanel;
    CRPanel *p = [[CRPanel alloc] initWithContentRect:CRWindowRect(r)
                                            styleMask:mask
                                              backing:NSBackingStoreBuffered
                                                defer:NO];
    if (!p) return NULL;
    p.kind = kind;
    p.styleBits = style;
    p.title = CRString(label);
    p.releasedWhenClosed = NO;
    p.animationBehavior = NSWindowAnimationBehaviorNone;
    p.hidesOnDeactivate = NO;
    p.opaque = NO;
    p.backgroundColor = NSColor.clearColor;
    p.hasShadow = kind > 0;
    p.acceptsMouseMovedEvents = YES;
    p.becomesKeyOnlyIfNeeded = NO;
    p.movable = kind == 1;
    p.restorable = NO;
    p.excludedFromWindowsMenu = kind != 1;
    p.restore = p.frame;
    if (kind == 1) {
        NSSize limit = p.screen.visibleFrame.size;
        p.contentMinSize = NSMakeSize(MIN(836, floor(limit.width * .9)), MIN(558, floor(limit.height * .9)));
    }
    CRSurface *view = [[CRSurface alloc] initWithFrame:(NSRect){NSZeroPoint, [p contentRectForFrameRect:p.frame].size}];
    view.autoresizingMask = NSViewWidthSizable | NSViewHeightSizable;
    view.wantsLayer = YES;
    p.contentView = view;
    p.delegate = p;
    [p makeFirstResponder:view];
    ApplyStyle(p);
    CRRemember(p);
    void *h = CRHandle(p);
    if (!CRMainWindow) {
        CRMainWindow = h;
        [receiver reopen:nil];
    }
    if (style & 0x10) cr_drop_target(h, true);
    return h;
}
void cr_dispose(void *h) {
    id obj = CRObject(h);
    if (!obj) return;
    NSScrollView *field = CRScroller(h);
    if (field) {
        [field removeFromSuperview];
        CRForget(h);
        return;
    }
    CRPanel *p = obj;
    for (NSNumber *tag in bindings.allKeys)
        if (bindings[tag].owner == (uintptr_t)h) [bindings removeObjectForKey:tag];
    if (CRMainWindow == h) {
        cr_status(h, false);
        cr_clip_watch(h, false);
        CRMainWindow = NULL;
    }
    cr_drop_target(h, false);
    CRRemoveEdits(p);
    p.delegate = nil;
    [p orderOut:nil];
    [p close];
    if (requestedWindow == p) requestedWindow = nil;
    CRForget(h);
    UpdateDock();
}
void cr_show(void *h, int32_t mode) {
    NSScrollView *field = CRScroller(h);
    if (field) {
        field.hidden = !mode;
        return;
    }
    CRPanel *p = CRObject(h);
    if (!p) return;
    if (!mode) {
        if (requestedWindow == p) requestedWindow = nil;
        [p orderOut:nil];
        RememberVisible(p);
        UpdateDock();
        return;
    }
    if (mode == 3) {
        [p miniaturize:nil];
        RememberVisible(p);
        return;
    }
    BOOL wasMinimized = p.miniaturized;
    if (wasMinimized) [p deminiaturize:nil];
    if (mode == 4 && !p.zoomed) [p zoom:nil];
    if (!wasMinimized && mode == 5 && p.kind == 1 && p.zoomed) [p zoom:nil];
    if (mode == 2 || !p.canBecomeKeyWindow) [p orderFrontRegardless];
    else {
        [p orderFront:nil];
        UpdateDock();
        CRActivate(p);
    }
    // 设置和挂架复用一扇无边框主窗，直接 orderFront 也可能结束最小化。
    if (p.taskbar && !p.miniaturized && !wasMinimized) cr_send(h, CRSize, 0, 0);
    RememberVisible(p);
}

static NSCursor *Cursor(intptr_t idValue) {
    switch (idValue) {
        case 32644:
            return NSCursor.resizeLeftRightCursor;
        case 32645:
            return NSCursor.resizeUpDownCursor;
        case 32646:
            return NSCursor.openHandCursor;
        case 32642:
        case 32643:
            return NSCursor.crosshairCursor;
        case 32515:
            return NSCursor.crosshairCursor;
        default:
            return NSCursor.arrowCursor;
    }
}
void cr_set(void *h, int32_t op, intptr_t v) {
    if (op == 4 && ((uintptr_t)h & 1)) {
        pid_t pid = CRWindowPID(h);
        if (pid > 0) [[NSRunningApplication runningApplicationWithProcessIdentifier:pid] activateWithOptions:0];
        return;
    }
    CRPanel *p = (CRPanel *)CRWindowForHandle(h);
    NSScrollView *field = CRScroller(h);
    switch (op) {
        case 1:
            p.styleBits = v ? p.styleBits | 8 : p.styleBits & ~8;
            ApplyStyle(p);
            break;
        case 2:
            p.taskbar = v != 0;
            ApplyStyle(p);
            UpdateDock();
            break;
        case 3:
            if (p.firstResponder != (field ? CRObject(h) : p.contentView))
                [p makeFirstResponder:field ? CRObject(h) : p.contentView];
            break;
        case 4:
            CRActivate(p);
            break;
        case 5: {
            void *before = capture;
            capture = v ? h : NULL;
            if (before && before != capture) cr_send(before, CRCancel, 0, 0);
            break;
        }
        case 6:
            p.sharingType = v ? NSWindowSharingNone : NSWindowSharingReadOnly;
            break;
        case 7:
            [Cursor(v) set];
            break;
        case 8:
            field.hasVerticalScroller = v != 0;
            break;
        case 9:
            if (v == 2) [p displayIfNeeded];
            else
                p.contentView.needsDisplay = YES;
            break;
        case 10:
            if (v) [NSApp requestUserAttention:NSInformationalRequest];
            break;
        case 11:
            [CATransaction flush];
            break;
        case 12:
            break; // CRSurface 自动注册进入及离开跟踪。
        case 13:
            CRApplyEditStyle(p, v != 0);
            break;
        case -20:
            p.styleBits = (uint32_t)v;
            ApplyStyle(p);
            break;
        case -21:
            p.maximized = v != 0;
            break;
    }
}
intptr_t cr_get(void *h, int32_t op) {
    @autoreleasepool {
        if (op == 5) return CRWindowPID(h);
        if (op == 6) return (intptr_t)round(NSEvent.doubleClickInterval * 1000.);
        if (op == 7) return keyError;
        if ((uintptr_t)h & 1) {
            NSDictionary *row = CRExternal(h);
            if (!row) return 0;
            BOOL visible = [row[(__bridge NSString *)kCGWindowIsOnscreen] boolValue];
            if (op == 1) return visible;
            if (op == 2) return !visible;
            if (op == 4) return (intptr_t)round(CRDisplayScale(CRDisplayForRect(CRExternalRect(h))) * 96);
            return op == 0;
        }
        if (!NSThread.isMainThread && (op == 1 || op == 2)) {
            @synchronized(visibleWindows) {
                BOOL visible = [visibleWindows containsObject:Tag(h)];
                return op == 1 ? visible : !visible;
            }
        }
        CRPanel *p = (CRPanel *)CRWindowForHandle(h);
        if (!p) return 0;
        NSScrollView *field = CRScroller(h);
        switch (op) {
            case 0:
                return 1;
            case 1:
                return p.visible && (!field || !field.hidden);
            case 2:
                return p.miniaturized;
            case 3:
                return p.kind == 1 && p.zoomed;
            case 4:
                return (intptr_t)round(p.backingScaleFactor * 96);
            case -16:
                return ((field ? !field.hidden : p.visible) ? 0x10000000 : 0) |
                       (field.hasVerticalScroller ? 0x200000 : 0);
            case -20:
                return p.styleBits;
            case -21:
                return p.maximized;
            default:
                return 0;
        }
    }
}
CRRect cr_pos(void *h, bool normal) {
    if ((uintptr_t)h & 1) {
        @autoreleasepool {
            return CRExternalRect(h);
        }
    }
    NSWindow *p = CRWindowForHandle(h);
    if (!p) return (CRRect){0, 0, 0, 0};
    NSScrollView *field = CRScroller(h);
    if (field) return CRPixelRect([p convertRectToScreen:[field convertRect:field.bounds toView:nil]]);
    NSRect frame = normal && ((CRPanel *)p).maximized ? ((CRPanel *)p).restore : p.frame;
    return CRPixelRect([p contentRectForFrameRect:frame]);
}
bool cr_move(void *h, CRRect r, uint32_t flags) {
    CRPanel *p = (CRPanel *)CRWindowForHandle(h);
    if (!p) return false;
    NSScrollView *field = CRScroller(h);
    if (field) {
        NSRect before = field.frame, next = CRNativeRect(r, MAX(1, p.backingScaleFactor));
        if (flags & 1) next.size = before.size;
        if (flags & 2) next.origin = before.origin;
        if (!NSEqualRects(next, before)) {
            field.frame = next;
            NSTextView *edit = (NSTextView *)field.documentView;
            // 单行编辑器横向滚动，按当前视口设置最小宽度，不把已输入的长文本截成多行。
            NSSize viewport = field.contentSize;
            BOOL single = edit.horizontallyResizable;
            edit.minSize = viewport;
            [edit setFrameSize:single ? NSMakeSize(MAX(viewport.width, edit.frame.size.width), viewport.height)
                                      : NSMakeSize(viewport.width, MAX(viewport.height, edit.frame.size.height))];
            if (single) {
                edit.textContainer.widthTracksTextView = NO;
                edit.textContainer.containerSize = edit.maxSize;
            }
        }
    } else {
        CRRect old = cr_pos(h, false);
        if (flags & 1) {
            r.w = old.w;
            r.h = old.h;
        }
        if (flags & 2) {
            r.x = old.x;
            r.y = old.y;
        }
        if (r.w <= 0 || r.h <= 0) return false;
        if (memcmp(&old, &r, sizeof(old))) {
            NSRect content = CRWindowRect(r);
            // setFrame: 不会自动套用手拖窗口的最小尺寸。程序定位、手拖与重开必须遵守同一限制。
            if (p.kind == 1) {
                NSSize min = p.contentMinSize;
                CGFloat top = NSMaxY(content);
                content.size.width = MAX(content.size.width, min.width);
                content.size.height = MAX(content.size.height, min.height);
                content.origin.y = top - content.size.height;
            }
            NSRect next = [p frameRectForContentRect:content];
            if (p.kind == 1) next = [p constrainFrameRect:next toScreen:p.screen];
            [p setFrame:next display:NO];
        }
    }
    if (flags & 64) cr_show(h, flags & 16 ? 2 : 1);
    return true;
}
void cr_corner(void *h, int32_t radius) {
    NSWindow *p = CRWindowForHandle(h);
    p.contentView.layer.cornerRadius = radius / MAX(p.backingScaleFactor, 1);
    p.contentView.layer.masksToBounds = YES;
}
bool cr_content(void *h, void *ctx) {
    CRPanel *p = (CRPanel *)CRWindowForHandle(h);
    if (!p) return false;
    CRSurface *v = (CRSurface *)p.contentView;
    if (!ctx) {
        v.pixels = nil;
        v.imageWidth = 0;
        return true;
    }
    size_t w = CGBitmapContextGetWidth(ctx), height = CGBitmapContextGetHeight(ctx);
    if (!w || !height || w * height > 80000000) return false;
    // 画布会在本轮提交后被控制器改写或释放。窗口独立持有不可变快照，重绘不持有 Rust 指针。
    CGContextFlush(ctx);
    v.imageWidth = (int)w;
    v.pixels = [NSData dataWithBytes:CGBitmapContextGetData(ctx) length:w * height * 4];
    v.skipHoles = p.kind == 0 && height >= 36;
    [v setNeedsDisplay:YES];
    [p displayIfNeeded];
    return v.pixels != nil;
}
bool cr_present(void *h, void *ctx, CRRect r, uint8_t alpha) {
    @autoreleasepool {
        CRPanel *p = (CRPanel *)CRWindowForHandle(h);
        if (!p || !cr_move(h, r, 16)) return false;
        CGFloat opacity = alpha / 255.;
        if (fabs(p.alphaValue - opacity) > .0001) p.alphaValue = opacity;
        return cr_content(h, ctx);
    }
}
void *cr_current(int32_t what) {
    switch (what) {
        case 1:
            return CRFront();
        case 2: {
            NSWindow *p = CRKeyboardWindow();
            id first = p.firstResponder;
            if (CRObject(CRHandle(first))) return CRHandle(first);
            return CRHandle(p);
        }
        case 3:
            return cr_clip_flags() & 4 ? CRClipboardOwner : NULL;
        case 5:
            return capture;
        default:
            return CRHandle(CRKeyboardWindow());
    }
}
bool cr_combo(void *h, int32_t op) {
    @autoreleasepool {
        switch (op) {
            case 0:
                return !NSWorkspace.sharedWorkspace.accessibilityDisplayShouldReduceMotion;
            case 1:
                return CRExternalPower();
            case 2: {
                CGDirectDisplayID screens[32];
                uint32_t n = 0;
                if (CGGetOnlineDisplayList(32, screens, &n) == kCGErrorSuccess)
                    for (uint32_t i = 0; i < n; i++)
                        if (CGDisplayIsInMirrorSet(screens[i])) return true;
                return false;
            }
            case 3: {
                NSAppearanceName matched = [NSApp.effectiveAppearance
                    bestMatchFromAppearancesWithNames:@[ NSAppearanceNameAqua, NSAppearanceNameDarkAqua ]];
                return [matched isEqualToString:NSAppearanceNameDarkAqua];
            }
            case 5:
            case 6: {
                CRPanel *p = (CRPanel *)CRWindowForHandle(h);
                if (!p || !p.visible) return false;
                BOOL skip = (p.collectionBehavior & NSWindowCollectionBehaviorIgnoresCycle) != 0;
                if (op == 6) return !p.taskbar && skip;
                return p.taskbar && !skip && p.level == NSNormalWindowLevel &&
                       (p.styleMask & NSWindowStyleMaskMiniaturizable) &&
                       NSApp.activationPolicy == NSApplicationActivationPolicyRegular;
            }
            case 4: {
                id obj = CRObject(h);
                return [obj isKindOfClass:NSTextView.class] && [(NSTextView *)obj hasMarkedText];
            }
            default:
                return false;
        }
    }
}
void cr_counts(uint32_t *a, uint32_t *b) {
    *a = (uint32_t)handles.count;
    *b = (uint32_t)clocks.count;
}
bool cr_verify_window(void *h, const char *path) {
    @autoreleasepool {
        NSWindow *p = CRWindowForHandle(h);
        if (!p || !CRTesting || !path) return false;
        NSView *v = p.contentView;
        [v layoutSubtreeIfNeeded];
        [v displayIfNeeded];
        NSBitmapImageRep *rep = [v bitmapImageRepForCachingDisplayInRect:v.bounds];
        if (!rep) return false;
        [v cacheDisplayInRect:v.bounds toBitmapImageRep:rep];
        NSData *png = [rep representationUsingType:NSBitmapImageFileTypePNG properties:@{}];
        return [png writeToFile:CRString(path) atomically:YES];
    }
}
