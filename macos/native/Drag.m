// 拖入先问共享控制器的落点，松手才取文件。拖出只授予复制，取消时不通知源端删除。
#import "Surface.h"

static __weak CRSurface *dragView;
static NSEvent *dragEvent;
static size_t serial;
static NSMutableDictionary<NSNumber *, NSData *> *inbox;

void CRListenDrag(NSView *v, NSEvent *event) {
    dragView = (CRSurface *)v;
    dragEvent = event;
}
void cr_drop_target(void *h, bool enable) {
    NSView *view = CRWindowForHandle(h).contentView;
    if (enable) [view registerForDraggedTypes:@[ NSPasteboardTypeFileURL, NSPasteboardTypeURL ]];
    else
        [view unregisterDraggedTypes];
}
CRBytes cr_dropped(size_t token) {
    NSData *data = inbox[@(token)];
    [inbox removeObjectForKey:@(token)];
    return CRData(data);
}
// 仅在验收进程中向真实窗口投递本轮创建的文件，后续接收与解码使用生产代码。
bool cr_verify_drop(void *h, const char *file) {
    if (!CRTesting || !CRObject(h) || !file) return false;
    NSString *path = CRString(file);
    if (!path.isAbsolutePath || ![NSFileManager.defaultManager fileExistsAtPath:path]) return false;
    if (!inbox) inbox = [NSMutableDictionary dictionary];
    inbox[@(++serial)] = [NSJSONSerialization dataWithJSONObject:@[ @4, @4, @[ path ] ] options:0 error:NULL];
    cr_send(h, CRFiles, serial, 0);
    return true;
}
static NSPoint Position(CRSurface *v, id<NSDraggingInfo> info) {
    NSPoint p = [v convertPoint:info.draggingLocation fromView:nil];
    CGFloat k = v.window.backingScaleFactor;
    return NSMakePoint(floor(p.x * k), floor(p.y * k));
}
static BOOL Allowed(CRSurface *v, id<NSDraggingInfo> info, BOOL commit) {
    if (!(info.draggingSourceOperationMask & NSDragOperationCopy)) return NO;
    if (CRHandle(v.window) != CRMainWindow)
        return [info.draggingPasteboard.types containsObject:NSPasteboardTypeFileURL];
    NSPoint p = Position(v, info);
    return cr_drop_allowed((int)p.x, (int)p.y, commit);
}
// 真实拖入与隔离验收都从粘贴板解析文件和网址，按原有顺序投递给窗口。
static BOOL Deliver(CRSurface *view, NSPasteboard *board, NSPoint pt) {
    NSArray *urls = [board readObjectsForClasses:@[ NSURL.class ] options:@{}];
    if (!urls.count || urls.count > 4096) return NO;
    NSMutableArray *paths = [NSMutableArray array];
    for (NSURL *u in urls) {
        if (u.isFileURL && (!u.host.length || [u.host.lowercaseString isEqualToString:@"localhost"]) &&
            u.path.isAbsolutePath) {
            [paths addObject:u.path];
        } else if (urls.count == 1 && CRHandle(view.window) == CRMainWindow && u.host.length &&
                   [@[ @"https", @"http" ] containsObject:u.scheme.lowercaseString]) {
            [paths addObject:u.absoluteString];
        } else
            return NO;
    }
    if (!inbox) inbox = [NSMutableDictionary dictionary];
    if (inbox.count >= 64) return NO;
    NSData *json = [NSJSONSerialization dataWithJSONObject:@[ @((int)pt.x), @((int)pt.y), paths ] options:0 error:NULL];
    if (!json) return NO;
    inbox[@(++serial)] = json;
    CRQueue((CREvent){(uintptr_t)CRHandle(view.window), CRFiles, serial, 0, (int)pt.x, (int)pt.y});
    return YES;
}
// 验收创建独立粘贴板，不读写用户剪贴板，也不模拟系统鼠标。
bool cr_verify_delivery(void *win, const uint8_t *json, size_t n, int32_t x, int32_t y, bool commit) {
    if (!CRTesting || !win || win != CRMainWindow || !json || !n) return false;
    CRSurface *view = (CRSurface *)CRWindowForHandle(win).contentView;
    NSArray *names = [NSJSONSerialization JSONObjectWithData:[NSData dataWithBytes:json length:n] options:0 error:NULL];
    if (![names isKindOfClass:NSArray.class] || !names.count || ![view isKindOfClass:CRSurface.class]) return false;
    NSMutableArray *items = [NSMutableArray array];
    for (NSString *name in names) {
        if (![name isKindOfClass:NSString.class]) return false;
        NSURL *url = name.isAbsolutePath ? [NSURL fileURLWithPath:name] : [NSURL URLWithString:name];
        if (!url || (!url.isFileURL && !url.host.length)) return false;
        [items addObject:url];
    }
    NSPasteboard *board = [NSPasteboard pasteboardWithUniqueName];
    BOOL ok = [board writeObjects:items] && cr_drop_allowed(x, y, commit);
    cr_send(win, CROver, ok, (uint16_t)x | ((uint32_t)(uint16_t)y << 16));
    if (commit && ok) {
        ok = Deliver(view, board, NSMakePoint(x, y));
        cr_send(win, CROver, 0, 0);
    }
    [board releaseGlobally];
    return ok;
}
bool cr_delivery_pending(void) {
    return CRTesting && inbox.count != 0;
}
@implementation CRSurface (Drag)
- (NSDragOperation)draggingEntered:(id<NSDraggingInfo>)info {
    return [self draggingUpdated:info];
}
- (NSDragOperation)draggingUpdated:(id<NSDraggingInfo>)info {
    BOOL ok = Allowed(self, info, NO);
    if (CRHandle(self.window) == CRMainWindow) {
        NSPoint p = Position(self, info);
        cr_send(CRMainWindow, CROver, ok, (uint16_t)(int)p.x | ((uint32_t)(uint16_t)(int)p.y << 16));
    }
    return ok ? NSDragOperationCopy : NSDragOperationNone;
}
- (void)draggingExited:(id<NSDraggingInfo>)info {
    if (CRHandle(self.window) == CRMainWindow) cr_send(CRMainWindow, CROver, 0, 0);
}
- (BOOL)prepareForDragOperation:(id<NSDraggingInfo>)sender {
    return Allowed(self, sender, YES);
}
- (BOOL)performDragOperation:(id<NSDraggingInfo>)info {
    if (!Allowed(self, info, YES)) return NO;
    if (!Deliver(self, info.draggingPasteboard, Position(self, info))) return NO;
    [self draggingExited:info];
    return YES;
}
@end

@interface CRDragSource : NSObject <NSDraggingSource>
@property BOOL done, success;
@end
@implementation CRDragSource
- (NSDragOperation)draggingSession:(NSDraggingSession *)s sourceOperationMaskForDraggingContext:(NSDraggingContext)c {
    return c == NSDraggingContextWithinApplication ? NSDragOperationNone : NSDragOperationCopy;
}
- (BOOL)ignoreModifierKeysForDraggingSession:(NSDraggingSession *)s {
    return YES;
}
- (void)draggingSession:(NSDraggingSession *)s endedAtPoint:(NSPoint)screenPoint operation:(NSDragOperation)operation {
    self.done = YES;
    self.success = (operation & NSDragOperationCopy) != 0;
}
@end

// 回拖区域临时放置不接收内容的目标视图，防止松手由其下方 Finder 接收。
@interface CRCancelView : NSView
@end
@implementation CRCancelView
- (NSDragOperation)draggingEntered:(id<NSDraggingInfo>)s {
    return NSDragOperationNone;
}
- (BOOL)performDragOperation:(id<NSDraggingInfo>)s {
    return NO;
}
@end
static NSPanel *CancelZone(CRRect r) {
    if (!r.w || !r.h) return nil;
    NSPanel *p = [[NSPanel alloc] initWithContentRect:CRWindowRect(r)
                                            styleMask:NSWindowStyleMaskBorderless | NSWindowStyleMaskNonactivatingPanel
                                              backing:NSBackingStoreBuffered
                                                defer:NO];
    p.opaque = NO;
    p.backgroundColor = [NSColor colorWithWhite:0 alpha:.005];
    p.hasShadow = NO;
    p.hidesOnDeactivate = NO;
    p.releasedWhenClosed = NO;
    p.level = NSStatusWindowLevel + 2;
    CRCancelView *v = [[CRCancelView alloc] initWithFrame:p.contentView.bounds];
    [v registerForDraggedTypes:@[ NSPasteboardTypeFileURL, NSPasteboardTypeURL, NSPasteboardTypeString ]];
    p.contentView = v;
    [p orderFrontRegardless];
    return p;
}
bool cr_drag(const uint8_t *payload, size_t n, bool right, CRRect strip, CRRect cancel) {
    @autoreleasepool {
        if (CRTesting || !dragView.window || !dragEvent ||
            dragEvent.type != (right ? NSEventTypeRightMouseDragged : NSEventTypeLeftMouseDragged))
            return false;
        NSData *bytes = [NSData dataWithBytes:payload length:n];
        NSArray *values = [NSJSONSerialization JSONObjectWithData:bytes options:0 error:NULL];
        if (values.count != 3) return false;
        NSString *text = values[0];
        NSArray *files = values[1];
        NSMutableArray *items = [NSMutableArray array];
        NSPoint origin = [dragView convertPoint:dragEvent.locationInWindow fromView:nil];
        for (NSString *file in files) {
            if (!file.isAbsolutePath || ![NSFileManager.defaultManager fileExistsAtPath:file]) return false;
            NSURL *url = [NSURL fileURLWithPath:file];
            NSDraggingItem *item = [[NSDraggingItem alloc] initWithPasteboardWriter:url];
            NSImage *icon = [NSWorkspace.sharedWorkspace iconForFile:file];
            CGFloat offset = MIN(items.count, 4) * 3;
            [item setDraggingFrame:NSMakeRect(origin.x - 18 + offset, origin.y - 18 + offset, 36, 36) contents:icon];
            [items addObject:item];
        }
        if (!items.count) {
            if (!text.length) return false;
            NSPasteboardItem *item = [NSPasteboardItem new];
            [item setString:text forType:NSPasteboardTypeString];
            if ([values[2] boolValue]) [item setString:text forType:NSPasteboardTypeURL];
            NSDraggingItem *drag = [[NSDraggingItem alloc] initWithPasteboardWriter:item];
            NSImage *icon = [NSImage imageWithSystemSymbolName:[values[2] boolValue] ? @"link" : @"doc.text"
                                      accessibilityDescription:nil];
            [drag setDraggingFrame:NSMakeRect(origin.x - 15, origin.y - 15, 30, 30) contents:icon];
            [items addObject:drag];
        }
        CRDragSource *source = [CRDragSource new];
        NSPanel *a = CancelZone(strip), *b = CancelZone(cancel);
        NSDraggingSession *s = [dragView beginDraggingSessionWithItems:items event:dragEvent source:source];
        s.animatesToStartingPositionsOnCancelOrFail = NO;
        dragEvent = nil;
        // 会话结束前只分发 AppKit 事件，不再次进入 Rust 的可变 App。
        while (s && !source.done) {
            @autoreleasepool {
                NSEvent *e = [NSApp nextEventMatchingMask:NSEventMaskAny
                                                untilDate:[NSDate dateWithTimeIntervalSinceNow:.04]
                                                   inMode:NSEventTrackingRunLoopMode
                                                  dequeue:YES];
                if (e) [NSApp sendEvent:e];
                [NSApp updateWindows];
            }
        }
        [a close];
        [b close];
        return source.success;
    }
}
