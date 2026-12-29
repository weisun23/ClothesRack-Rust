// 交互对话框均由应用主线程打开，不把选项、口令或用户内容写入日志。
#import "Rack.h"
#import <ServiceManagement/ServiceManagement.h>

@interface CROptions : NSObject
@property uint32_t selection;
@end
@implementation CROptions
- (void)choose:(NSMenuItem *)item {
    self.selection = (uint32_t)item.tag;
}
@end
static CROptions *options;
void *cr_menu(void) {
    if (!options) options = [CROptions new];
    NSMenu *menu = [NSMenu new];
    menu.autoenablesItems = NO;
    return (__bridge_retained void *)menu;
}
void cr_option(void *h, uint32_t ident, const char *label, bool checked, void *child) {
    NSMenu *menu = (__bridge NSMenu *)h;
    if (!child && !ident) {
        [menu addItem:NSMenuItem.separatorItem];
        return;
    }
    NSMenuItem *item = [[NSMenuItem alloc] initWithTitle:CRString(label)
                                                  action:child ? NULL : @selector(choose:)
                                           keyEquivalent:@""];
    item.target = options;
    item.tag = ident;
    item.state = checked ? NSControlStateValueOn : NSControlStateValueOff;
    if (child) item.submenu = CFBridgingRelease(child);
    [menu addItem:item];
}
// 读取实际 AppKit 菜单，含子项，同时释放菜单所有权，避免验收只检查 Rust 枚举。
bool cr_verify_pin_menu(void *h) {
    NSMenu *menu = CFBridgingRelease(h);
    if (!CRTesting || !menu || menu.numberOfItems > 20) return false;
    NSMutableIndexSet *commands = [NSMutableIndexSet indexSet];
    for (NSMenuItem *entry in menu.itemArray) {
        for (NSMenuItem *item in entry.submenu.itemArray ?: @[ entry ])
            if (item.tag > 0 && item.enabled && item.action == @selector(choose:))
                [commands addIndex:(NSUInteger)item.tag];
    }
    for (NSUInteger i = 1; i <= 30; ++i)
        if (i != 2 && ![commands containsIndex:i]) return false;
    return true;
}
static void *menuOwner;
void cr_select_first(void *h) {
    if (CRTesting) menuOwner = h;
}
uint32_t cr_popup(void *owner, void *m) {
    NSMenu *menu = CFBridgingRelease(m);
    options.selection = 0;
    if (CRTesting && menuOwner && CRWindowForHandle(menuOwner) == CRWindowForHandle(owner)) {
        menuOwner = NULL;
        for (NSMenuItem *item in menu.itemArray)
            if (!item.separatorItem && item.enabled) {
                [menu performActionForItemAtIndex:[menu indexOfItem:item]];
                break;
            }
    }
    if (!CRTesting) [menu popUpMenuPositioningItem:nil atLocation:NSEvent.mouseLocation inView:nil];
    return options.selection;
}
static NSModalResponse Dialog(NSAlert *alert) {
    [NSApp activate];
    alert.window.level = NSStatusWindowLevel + 4;
    return [alert runModal];
}
int32_t cr_alert(const char *title, const char *body, uint32_t flags) {
    @autoreleasepool {
        [NSApplication sharedApplication];
        NSAlert *alert = [NSAlert new];
        alert.messageText = CRString(title);
        alert.informativeText = CRString(body);
        alert.alertStyle = (flags & 0x30) ? NSAlertStyleWarning : NSAlertStyleInformational;
        BOOL choice = (flags & 15) == 3 || (flags & 15) == 4;
        [alert addButtonWithTitle:choice ? @"是" : @"确定"];
        if (choice) {
            [alert addButtonWithTitle:@"否"];
            if ((flags & 15) == 3) [alert addButtonWithTitle:@"取消"];
            // 删除、覆盖等操作不能被上一个窗口尚未释放的回车键确认。
            alert.buttons.firstObject.keyEquivalent = @"";
            alert.buttons.lastObject.keyEquivalent = @"\r";
        }
        if (CRTesting)
            return choice && [alert.buttons.lastObject.keyEquivalent isEqualToString:@"\r"] &&
                           !alert.buttons.firstObject.keyEquivalent.length
                       ? 2
                       : 0;
        NSModalResponse code = Dialog(alert);
        if (!choice) return 1;
        return code == NSAlertFirstButtonReturn ? 6 : code == NSAlertSecondButtonReturn ? 7 : 2;
    }
}
bool cr_verify_cancel(void) {
    return CRTesting && cr_alert("晾衣架", "验收默认操作", 4) == 2 && cr_alert("晾衣架", "保留草稿", 3) == 2;
}
static __weak NSTextField *shortcut;
bool CRReceiveKey(uint32_t hotkey) {
    if (!shortcut) return false;
    uint32_t key = hotkey >> 16, mask = hotkey & 15;
    if ((key == 8 || key == 46) && !mask) {
        shortcut.stringValue = @"";
        return true;
    }
    NSString *s = nil;
    if (key >= 112 && key <= 131) s = [NSString stringWithFormat:@"F%d", key - 111];
    else if (key == 32 && mask)
        s = @"Space";
    else if ((mask & 11) && ((key >= 'A' && key <= 'Z') || (key >= '0' && key <= '9')))
        s = [NSString stringWithFormat:@"%c", (char)key];
    if (!s) return false;
    shortcut.stringValue =
        [NSString stringWithFormat:@"%@%@%@%@%@", mask & 2 ? @"Cmd+" : @"", mask & 1 ? @"Option+" : @"",
                                   mask & 4 ? @"Shift+" : @"", mask & 8 ? @"Control+" : @"", s];
    [shortcut selectText:nil];
    return true;
}
bool cr_verify_hotkey(void) {
    if (!CRTesting) return false;
    NSTextField *field = [NSTextField new];
    shortcut = field;
    bool ok = CRReceiveKey(112u << 16) && [field.stringValue isEqualToString:@"F1"] && CRReceiveKey((83u << 16) | 3u) &&
              [field.stringValue isEqualToString:@"Cmd+Option+S"] && CRReceiveKey(8u << 16) &&
              !field.stringValue.length;
    shortcut = nil;
    return ok;
}
CRBytes cr_dialog(const char *title, const char *body, uint32_t flags, bool *copy) {
    @autoreleasepool {
        if (CRTesting) return (CRBytes){0};
        BOOL multi = flags & 1, record = flags & 2, note = flags & 4, readonly = flags & 8, secret = flags & 16;
        NSAlert *alert = [NSAlert new];
        alert.messageText = CRString(title);
        [alert addButtonWithTitle:readonly ? @"完成" : note ? @"保存并复制" : @"确定"];
        if (note) [alert addButtonWithTitle:@"仅保存"];
        if (!readonly) [alert addButtonWithTitle:@"取消"].keyEquivalent = @"\e";
        NSView *input;
        if (multi) {
            NSRect frame = NSMakeRect(0, 0, MIN(574, MAX(300, NSScreen.mainScreen.visibleFrame.size.width - 210)), 260);
            NSScrollView *scroll = [[NSScrollView alloc] initWithFrame:frame];
            scroll.borderType = NSBezelBorder;
            scroll.hasVerticalScroller = YES;
            NSTextView *v = [[NSTextView alloc] initWithFrame:(NSRect){NSZeroPoint, scroll.contentSize}];
            v.richText = NO;
            v.importsGraphics = NO;
            v.editable = !readonly;
            v.selectable = YES;
            v.allowsUndo = YES;
            v.automaticQuoteSubstitutionEnabled = NO;
            v.automaticDashSubstitutionEnabled = NO;
            v.automaticTextReplacementEnabled = NO;
            v.font = [NSFont systemFontOfSize:15];
            v.textContainerInset = NSMakeSize(7, 8);
            v.verticallyResizable = YES;
            v.horizontallyResizable = NO;
            v.autoresizingMask = NSViewWidthSizable;
            v.textContainer.widthTracksTextView = YES;
            v.string = CRString(body);
            scroll.documentView = v;
            alert.accessoryView = scroll;
            input = v;
            if (!readonly) alert.informativeText = @"⌘ Return 确认，Esc 取消";
        } else {
            NSRect box = NSMakeRect(0, 0, 410, 26);
            NSTextField *f =
                secret ? [[NSSecureTextField alloc] initWithFrame:box] : [[NSTextField alloc] initWithFrame:box];
            f.usesSingleLineMode = YES;
            [(NSTextFieldCell *)f.cell setScrollable:YES];
            f.font = [NSFont systemFontOfSize:15];
            f.stringValue = secret ? @"" : CRString(body);
            alert.accessoryView = f;
            input = f;
            if (record) {
                shortcut = f;
                alert.informativeText = @"直接按下组合键，或手工输入。按 Delete 清除。";
            }
        }
        alert.window.initialFirstResponder = input;
        id monitor = [NSEvent
            addLocalMonitorForEventsMatchingMask:NSEventMaskKeyDown
                                         handler:^NSEvent *(NSEvent *e) {
                                             if (e.window != alert.window) return e;
                                             id first = alert.window.firstResponder;
                                             if ([first isKindOfClass:NSTextView.class] && [first hasMarkedText])
                                                 return e;
                                             uint32_t key = CRVirtualKey(e.keyCode);
                                             if (key == 27) {
                                                 [NSApp abortModal];
                                                 return nil;
                                             }
                                             if (multi && key == 13 && (e.modifierFlags & NSEventModifierFlagCommand)) {
                                                 [alert.buttons.firstObject performClick:nil];
                                                 return nil;
                                             }
                                             if (record) {
                                                 NSUInteger mod = e.modifierFlags;
                                                 uint32_t mask = ((mod & NSEventModifierFlagCommand) ? 2 : 0) |
                                                                 ((mod & NSEventModifierFlagOption) ? 1 : 0) |
                                                                 ((mod & NSEventModifierFlagShift) ? 4 : 0) |
                                                                 ((mod & NSEventModifierFlagControl) ? 8 : 0);
                                                 if (CRReceiveKey(key << 16 | mask)) return nil;
                                             }
                                             return e;
                                         }];
        NSModalResponse result = Dialog(alert);
        if (monitor) [NSEvent removeMonitor:monitor];
        shortcut = nil;
        if (readonly) return CRText(@"");
        if (result != NSAlertFirstButtonReturn && !(note && result == NSAlertSecondButtonReturn)) return (CRBytes){0};
        *copy = note && result == NSAlertFirstButtonReturn;
        return CRText(multi ? [(NSTextView *)input string] : [(NSTextField *)input stringValue]);
    }
}
static NSArray<UTType *> *Types(NSString *ext, BOOL save) {
    NSArray *suffix = @[ ext ];
    if ([ext isEqualToString:@"png"])
        suffix = save ? @[ @"png", @"jpg", @"jpeg", @"bmp", @"webp" ]
                      : @[ @"png", @"jpg", @"jpeg", @"bmp", @"gif", @"tif", @"tiff", @"ico", @"webp" ];
    if ([ext isEqualToString:@"yaml"]) suffix = @[ @"yaml", @"yml" ];
    if ([ext isEqualToString:@"video"]) suffix = @[ @"mp4", @"gif" ];
    NSMutableArray *types = [NSMutableArray array];
    for (NSString *s in suffix)
        if (s.length) {
            UTType *t = [UTType typeWithFilenameExtension:s];
            if (t) [types addObject:t];
        }
    return types;
}
CRBytes cr_pick(int32_t mode, const char *ext) {
    @autoreleasepool {
        if (CRTesting) return (CRBytes){0};
        NSString *suffix = CRString(ext);
        [NSApp activate];
        if (mode == 1) {
            NSSavePanel *save = NSSavePanel.savePanel;
            save.level = NSStatusWindowLevel + 4;
            save.canCreateDirectories = YES;
            save.extensionHidden = NO;
            save.allowedContentTypes = Types(suffix, YES);
            if (suffix.length) save.nameFieldStringValue = [@"晾衣架." stringByAppendingString:suffix];
            return [save runModal] == NSModalResponseOK ? CRText(save.URL.path) : (CRBytes){0};
        }
        NSOpenPanel *panel = NSOpenPanel.openPanel;
        panel.level = NSStatusWindowLevel + 4;
        panel.canChooseDirectories = mode == 4;
        panel.canChooseFiles = mode != 4;
        panel.allowsMultipleSelection = mode == 2 || mode == 3;
        panel.resolvesAliases = NO;
        panel.treatsFilePackagesAsDirectories = NO;
        if ([suffix isEqualToString:@"exe"]) {
            // 会议保护、分场景和自动收纳在 Mac 上按 .app 包名匹配前台应用。
            panel.allowedContentTypes = @[ UTTypeApplicationBundle ];
            panel.directoryURL = [NSURL fileURLWithPath:@"/Applications" isDirectory:YES];
        } else if (mode == 4)
            panel.message = suffix;
        else if (mode == 3 || suffix.length)
            panel.allowedContentTypes = Types(mode == 3 ? @"png" : suffix, NO);
        if ([panel runModal] != NSModalResponseOK) return (CRBytes){0};
        if (!panel.allowsMultipleSelection) return CRText(panel.URL.path);
        NSMutableArray *items = [NSMutableArray array];
        for (NSURL *url in panel.URLs)
            if (url.isFileURL) [items addObject:url.path];
        return CRJSON(items);
    }
}
int64_t cr_tint(uint32_t initial) {
    @autoreleasepool {
        if (CRTesting) return -1;
        NSAlert *alert = [NSAlert new];
        alert.messageText = @"选择颜色";
        alert.informativeText = @"点按色块打开系统调色板";
        NSColorWell *swatch = [[NSColorWell alloc] initWithFrame:NSMakeRect(0, 0, 208, 42)];
        swatch.color = [NSColor colorWithSRGBRed:(initial >> 16 & 255) / 255.
                                           green:(initial >> 8 & 255) / 255.
                                            blue:(initial & 255) / 255.
                                           alpha:1];
        alert.accessoryView = swatch;
        [alert addButtonWithTitle:@"确定"];
        [alert addButtonWithTitle:@"取消"];
        NSColorPanel *panel = NSColorPanel.sharedColorPanel;
        NSInteger old = panel.level;
        panel.level = NSStatusWindowLevel + 5;
        [swatch activate:YES];
        NSModalResponse code = Dialog(alert);
        [swatch deactivate];
        [panel orderOut:nil];
        panel.level = old;
        NSColor *color = [swatch.color colorUsingColorSpace:NSColorSpace.sRGBColorSpace];
        if (!color || code != NSAlertFirstButtonReturn) return -1;
        return 0xff000000 | ((int)round(color.redComponent * 255) << 16) |
               ((int)round(color.greenComponent * 255) << 8) | (int)round(color.blueComponent * 255);
    }
}

// 使用系统 ICU 转写表离线转换，不发送用户内容。
CRBytes cr_chinese(const char *s, bool traditional) {
    @autoreleasepool {
        NSMutableString *out = [CRString(s) mutableCopy];
        CFStringRef transform = traditional ? CFSTR("Hans-Hant") : CFSTR("Hant-Hans");
        return CFStringTransform((__bridge CFMutableStringRef)out, NULL, transform, false) ? CRText(out) : (CRBytes){0};
    }
}
// 文件只接受本机绝对路径。浏览器仅打开用户明确操作的 HTTP(S) 地址。
bool cr_open(const char *name, int32_t operation) {
    @autoreleasepool {
        if (CRTesting) return false;
        NSString *s = CRString(name);
        NSFileManager *fm = NSFileManager.defaultManager;
        if (operation == 2) {
            if (!s.isAbsolutePath || ![fm fileExistsAtPath:s]) return false;
            return [fm trashItemAtURL:[NSURL fileURLWithPath:s] resultingItemURL:NULL error:NULL];
        }
        NSWorkspace *ws = NSWorkspace.sharedWorkspace;
        if (operation == 32 || operation == 34) {
            NSURL *app = [ws URLForApplicationWithBundleIdentifier:operation == 32 ? @"com.apple.calculator"
                                                                                   : @"com.apple.TextEdit"];
            return app && [ws openURL:app];
        }
        if (operation == 33)
            return [ws
                openURL:[NSURL URLWithString:@"x-apple.systempreferences:com.apple.preference.universalaccess?Zoom"]];
        if (operation == 35) {
            [NSApp orderFrontCharacterPalette:nil];
            return true;
        }
        if ([s isEqualToString:@"ms-settings:startupapps"]) {
            [SMAppService openSystemSettingsLoginItems];
            return true;
        }
        if ([s isEqualToString:@"shell:RecycleBinFolder"])
            s = [NSHomeDirectory() stringByAppendingPathComponent:@".Trash"];
        if (s.isAbsolutePath && [fm fileExistsAtPath:s]) {
            NSURL *url = [NSURL fileURLWithPath:s];
            if (operation == 1) {
                [ws activateFileViewerSelectingURLs:@[ url ]];
                return true;
            }
            return [ws openURL:url];
        }
        NSURL *url = [NSURL URLWithString:s];
        return operation == 0 && url.host.length &&
               [@[ @"https", @"http" ] containsObject:url.scheme.lowercaseString] && [ws openURL:url];
    }
}
CRBytes cr_path(int32_t kind) {
    @autoreleasepool {
        if (!kind) {
            id location = [[NSUserDefaults.standardUserDefaults persistentDomainForName:@"com.apple.screencapture"]
                objectForKey:@"location"];
            if ([location isKindOfClass:NSString.class] &&
                [(NSString *)location stringByExpandingTildeInPath].isAbsolutePath) {
                return CRText([(NSString *)location stringByExpandingTildeInPath]);
            }
        }
        NSSearchPathDirectory dir = kind ? NSPicturesDirectory : NSDesktopDirectory;
        return CRText([NSFileManager.defaultManager URLsForDirectory:dir inDomains:NSUserDomainMask].firstObject.path);
    }
}
