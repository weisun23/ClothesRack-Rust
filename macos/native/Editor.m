// 工具箱、搜索和随手记使用系统文本输入，保留中文组词、撤销、粘贴和辅助功能。
#import "Rack.h"

@interface CRTextView : NSTextView
@property NSInteger number;
@property BOOL multiline;
@property BOOL modified;
@property BOOL programmatic;
@property NSUInteger limit;
@property (nonatomic, copy) NSString *hint;
@end

static NSString *Normalize(NSString *text) {
    return [[text stringByReplacingOccurrencesOfString:@"\r\n"
                                            withString:@"\n"] stringByReplacingOccurrencesOfString:@"\r"
                                                                                        withString:@"\n"];
}
static NSColor *Ink(uint32_t c) {
    return [NSColor colorWithSRGBRed:(c & 255) / 255.
                               green:((c >> 8) & 255) / 255.
                                blue:((c >> 16) & 255) / 255.
                               alpha:1.];
}
@implementation CRTextView
- (BOOL)acceptsFirstMouse:(NSEvent *)event {
    return YES;
}
- (void)drawRect:(NSRect)dirty {
    [super drawRect:dirty];
    if (!self.string.length && self.hint.length) {
        NSDictionary *attr = @{
            NSFontAttributeName : self.font ?: [NSFont systemFontOfSize:14],
            NSForegroundColorAttributeName : NSColor.placeholderTextColor
        };
        [self.hint drawInRect:NSInsetRect(self.bounds, 3, 1) withAttributes:attr];
    }
}
- (BOOL)shouldChangeTextInRange:(NSRange)range replacementString:(NSString *)str {
    if (range.location != NSNotFound && self.limit && str &&
        self.string.length - range.length + str.length > self.limit) {
        NSBeep();
        return NO;
    }
    return [super shouldChangeTextInRange:range replacementString:str];
}
- (void)insertText:(id)value replacementRange:(NSRange)range {
    if (!self.multiline) {
        NSString *s = [value isKindOfClass:NSAttributedString.class] ? [value string] : value;
        value =
            [[s componentsSeparatedByCharactersInSet:NSCharacterSet.newlineCharacterSet] componentsJoinedByString:@" "];
    }
    [super insertText:value replacementRange:range];
}
- (void)didChangeText {
    [super didChangeText];
    if (self.hasMarkedText) return;
    if (!self.programmatic) {
        self.modified = YES;
        if (self.number) cr_send(CRHandle(self.window), CREdited, self.number, 0);
    }
}
- (BOOL)performKeyEquivalent:(NSEvent *)e {
    if (self.window.firstResponder == self && e.type == NSEventTypeKeyDown &&
        (e.modifierFlags & NSEventModifierFlagCommand)) {
        uint32_t key = CRVirtualKey(e.keyCode);
        if (key == 13 || key == 9 || key == 'S' || key == 'F' || key == 'K' || key == 'W' || key == 'O' || key == 'N' ||
            key == 187 || key == 189) {
            CRKeyEvent(self, e, CRKeyDown);
            return YES;
        }
    }
    return [super performKeyEquivalent:e];
}
- (void)keyDown:(NSEvent *)e {
    uint32_t key = CRVirtualKey(e.keyCode);
    if (self.hasMarkedText) {
        [super keyDown:e];
        return;
    }
    if (key == 27 || key == 9 || (key == 13 && (!self.multiline || e.modifierFlags & NSEventModifierFlagCommand)) ||
        (!self.multiline && (key == 38 || key == 40))) {
        CRKeyEvent(self, e, CRKeyDown);
        return;
    }
    [super keyDown:e];
}
- (void)keyUp:(NSEvent *)event {
    [super keyUp:event];
    CRKeyEvent(self, event, CRKeyUp);
}
- (void)mouseDown:(NSEvent *)event {
    [super mouseDown:event];
    if (event.clickCount == 2) cr_send(CRHandle(self), CRDouble, 0, 0);
    cr_send(CRHandle(self), CRUp, 0, 0);
}
- (void)scrollWheel:(NSEvent *)e {
    if (e.modifierFlags & NSEventModifierFlagCommand) {
        CRRect r = CRPixelRect([self.window convertRectToScreen:(NSRect){e.locationInWindow, NSZeroSize}]);
        CRQueue((CREvent){(uintptr_t)CRHandle(self), CRWheel,
                          (uint32_t)(uint16_t)(e.scrollingDeltaY > 0 ? 120 : -120) << 16,
                          (uint16_t)r.x | ((uint32_t)(uint16_t)r.y << 16), r.x, r.y});
        return;
    }
    [super scrollWheel:e];
}
@end

static CRTextView *Field(void *h) {
    id obj = CRObject(h);
    return [obj isKindOfClass:CRTextView.class] ? obj : nil;
}
NSScrollView *CRScroller(void *h) {
    return Field(h).enclosingScrollView;
}
void CRRemoveEdits(NSWindow *window) {
    for (NSView *v in window.contentView.subviews.copy) {
        if (![v isKindOfClass:NSScrollView.class]) continue;
        id edit = [(NSScrollView *)v documentView];
        CRForget(CRHandle(edit));
        [v removeFromSuperview];
    }
}
void CRApplyEditStyle(NSWindow *p, bool dark) {
    NSAppearanceName name = dark ? NSAppearanceNameDarkAqua : NSAppearanceNameAqua;
    if ([p.appearance.name isEqualToString:name]) return;
    p.appearance = [NSAppearance appearanceNamed:name];
    for (NSView *v in p.contentView.subviews) {
        if (![v isKindOfClass:NSScrollView.class]) continue;
        CRTextView *edit = (CRTextView *)[(NSScrollView *)v documentView];
        edit.backgroundColor = dark ? Ink(0x32251a) : NSColor.whiteColor;
        edit.insertionPointColor = dark ? NSColor.whiteColor : NSColor.blackColor;
        edit.textColor = dark ? Ink(0xfaf1ea) : Ink(0x45301b);
    }
}
void *cr_edit(void *h, CRRect r, bool multi, bool visible, bool readonly, size_t tag) {
    NSWindow *p = CRWindowForHandle(h);
    if (!p) return NULL;
    NSRect frame = CRNativeRect(r, MAX(1, p.backingScaleFactor));
    NSScrollView *scroll = [[NSScrollView alloc] initWithFrame:frame];
    scroll.borderType = NSNoBorder;
    scroll.hasVerticalScroller = multi;
    scroll.autohidesScrollers = YES;
    scroll.drawsBackground = NO;
    CRTextView *edit = [[CRTextView alloc] initWithFrame:(NSRect){NSZeroPoint, scroll.contentSize}];
    edit.number = tag;
    edit.multiline = multi;
    edit.limit = 8000000;
    edit.richText = NO;
    edit.importsGraphics = NO;
    edit.allowsUndo = YES;
    edit.editable = !readonly;
    edit.selectable = YES;
    edit.usesFindPanel = NO;
    edit.automaticQuoteSubstitutionEnabled = NO;
    edit.automaticDashSubstitutionEnabled = NO;
    edit.automaticTextReplacementEnabled = NO;
    edit.automaticSpellingCorrectionEnabled = NO;
    edit.automaticLinkDetectionEnabled = NO;
    edit.continuousSpellCheckingEnabled = NO;
    edit.automaticTextCompletionEnabled = NO;
    edit.smartInsertDeleteEnabled = NO;
    edit.font = [NSFont systemFontOfSize:15];
    edit.minSize = scroll.contentSize;
    // 工具页先以 1×1 创建控件。先解除单行文本容器的宽度跟踪，再给出有限的排版宽度，
    // 否则 AppKit 会沿用初始窄宽，搜索词、数字和日期每个字符占一行。
    edit.maxSize = NSMakeSize(10000000, 10000000);
    edit.verticallyResizable = multi;
    edit.horizontallyResizable = !multi;
    edit.autoresizingMask = multi ? NSViewWidthSizable : NSViewHeightSizable;
    edit.textContainer.widthTracksTextView = multi;
    edit.textContainer.heightTracksTextView = NO;
    edit.textContainer.containerSize =
        NSMakeSize(multi ? scroll.contentSize.width : edit.maxSize.width, edit.maxSize.height);
    if (!multi) {
        edit.textContainer.maximumNumberOfLines = 1;
        edit.textContainer.lineBreakMode = NSLineBreakByClipping;
    }
    edit.textContainer.lineFragmentPadding = 2;
    edit.textContainerInset = NSMakeSize(0, 1);
    scroll.documentView = edit;
    scroll.hidden = !visible;
    [p.contentView addSubview:scroll];
    CRRemember(edit);
    return CRHandle(edit);
}
int32_t cr_edit_font(void *h, int32_t size, bool mono) {
    CRTextView *v = Field(h);
    if (!v) return 0;
    CGFloat k = MAX(1, v.window.backingScaleFactor);
    CGFloat pt = MAX(5, size / k);
    v.font = mono ? [NSFont monospacedSystemFontOfSize:pt weight:NSFontWeightRegular] : [NSFont systemFontOfSize:pt];
    return MAX(size, (int32_t)ceil(k * [v.layoutManager defaultLineHeightForFont:v.font]));
}
int32_t cr_get_text(void *h, uint16_t *data, int32_t n) {
    CRTextView *field = Field(h);
    NSString *s = field ? field.string : CRWindowForHandle(h).title;
    if (!data || n <= 0) return (int32_t)MIN(s.length, INT32_MAX);
    NSUInteger count = MIN(n - 1, s.length);
    if (count < s.length && count && CFStringIsSurrogateHighCharacter([s characterAtIndex:count - 1])) count--;
    [s getCharacters:data range:NSMakeRange(0, count)];
    data[count] = 0;
    return (int32_t)count;
}
void cr_set_text(void *h, const uint16_t *s) {
    CRTextView *v = Field(h);
    if (!v) {
        CRWindowForHandle(h).title = CRWide(s);
        return;
    }
    NSString *value = Normalize(CRWide(s));
    v.programmatic = YES;
    if (![v.string isEqualToString:value]) {
        v.string = value;
        if (!v.multiline && v.number) cr_send(CRHandle(v.window), CREdited, v.number, 0);
        [v setSelectedRange:NSMakeRange(0, 0)];
        [v scrollRangeToVisible:v.selectedRange];
        [v.undoManager removeAllActionsWithTarget:v];
    }
    v.programmatic = NO;
    v.modified = NO;
}
// 共享控制器以 UTF-16 偏移定位光标，AppKit 返回的 NSRange 与之相同。便签高度按排版后的软换行计算。
static intptr_t LineQuery(CRTextView *v, uint32_t cmd, size_t p, intptr_t arg) {
    NSLayoutManager *layout = v.layoutManager;
    [layout ensureLayoutForTextContainer:v.textContainer];
    NSUInteger count = layout.numberOfGlyphs;
    NSUInteger index = (p == SIZE_MAX) ? v.selectedRange.location : MIN(p, v.string.length);
    NSUInteger goal = cmd == 0xc9 && index < v.string.length ? [layout glyphIndexForCharacterAtIndex:index] : count;
    NSInteger line = 0, first = -1;
    CGFloat top = NSMinY(v.visibleRect);
    for (NSUInteger i = 0; i < count;) {
        NSRange range = {0};
        NSRect box = [layout lineFragmentRectForGlyphAtIndex:i effectiveRange:&range];
        if (!range.length) break;
        if (first < 0 && NSMaxY(box) > top) first = line;
        if (cmd == 0xc9 && goal < NSMaxRange(range)) return line;
        if (cmd == 0xbb && p == (NSUInteger)line) return [layout characterIndexForGlyphAtIndex:i];
        if (cmd == 0xce && first >= 0) return first;
        i = NSMaxRange(range);
        line++;
    }
    BOOL blank = (!count || [v.string hasSuffix:@"\n"]);
    if (cmd == 0xbb) return blank && p == (NSUInteger)line ? (intptr_t)v.string.length : -1;
    if (cmd == 0xc9) return MAX(0, line - (blank ? 0 : 1));
    if (cmd == 0xce) return MAX(0, first);
    if (cmd == 0xb6) {
        CGFloat step = [layout defaultLineHeightForFont:v.font];
        [v scrollPoint:NSMakePoint(v.visibleRect.origin.x, MAX(0, top + arg * step))];
        return 1;
    }
    return line + blank;
}
// 用真实排版后的字形检查内容是否全部在同一行内，避免只回读字符串而漏掉裁剪。
bool cr_verify_line(void *h) {
    CRTextView *v = Field(h);
    if (!CRTesting || !v || v.multiline || v.enclosingScrollView.hidden || !v.string.length) return false;
    NSLayoutManager *layout = v.layoutManager;
    [layout ensureLayoutForTextContainer:v.textContainer];
    NSRange glyphs = [layout glyphRangeForTextContainer:v.textContainer];
    NSRange text = [layout characterRangeForGlyphRange:glyphs actualGlyphRange:NULL];
    NSRect box = [layout boundingRectForGlyphRange:glyphs inTextContainer:v.textContainer];
    return glyphs.length && text.location == 0 && text.length == v.string.length && LineQuery(v, 0xba, 0, 0) == 1 &&
           NSWidth(box) > 0 && NSWidth(box) <= NSWidth(v.visibleRect) + 1 &&
           NSHeight(box) <= NSHeight(v.visibleRect) + 1;
}
intptr_t cr_edit_command(void *h, uint32_t cmd, size_t p, intptr_t arg) {
    CRTextView *v = Field(h);
    if (!v) {
        if (cmd == 0x10) [CRWindowForHandle(h) performClose:nil];
        return 0;
    }
    NSRange sel = v.selectedRange;
    NSUInteger n = v.string.length;
    switch (cmd) {
        case 0x30:
            return cr_edit_font(h, (int32_t)(p >> 1), p & 1);
        case 0xb0:
            if (p) *(uint32_t *)p = (uint32_t)sel.location;
            if (arg) *(uint32_t *)arg = (uint32_t)NSMaxRange(sel);
            return sel.location > 65535 || NSMaxRange(sel) > 65535 ? -1
                                                                   : (intptr_t)(sel.location | (NSMaxRange(sel) << 16));
        case 0xb1: {
            NSUInteger start = p == SIZE_MAX ? NSMaxRange(sel) : MIN(p, n);
            NSUInteger end = p == SIZE_MAX ? start : arg < 0 ? n : MIN((size_t)arg, n);
            [v setSelectedRange:NSMakeRange(MIN(start, end), MAX(start, end) - MIN(start, end))];
            return 1;
        }
        case 0xb7:
            [v scrollRangeToVisible:sel];
            return 1;
        case 0xb8:
            return v.modified;
        case 0xb9:
            v.modified = p != 0;
            return 1;
        case 0xba:
        case 0xbb:
        case 0xb6:
        case 0xc9:
        case 0xce:
            return LineQuery(v, cmd, p, arg);
        case 0xc2: {
            NSString *newValue = Normalize(CRWide((const uint16_t *)arg));
            if (!v.editable || n - sel.length + newValue.length > v.limit) return 0;
            if (p) [v insertText:newValue replacementRange:sel];
            else {
                // 直接替换空的富文本存储会退回系统默认字号。新结果应继承编辑器当前字体，再由共享逻辑着色。
                NSFont *font = v.font ?: [NSFont systemFontOfSize:15];
                NSAttributedString *replacement = [[NSAttributedString alloc]
                    initWithString:newValue
                        attributes:@{
                            NSFontAttributeName : font,
                            NSForegroundColorAttributeName : v.textColor ?: NSColor.textColor
                        }];
                [v.textStorage replaceCharactersInRange:sel withAttributedString:replacement];
                [v setSelectedRange:NSMakeRange(sel.location + newValue.length, 0)];
            }
            return 1;
        }
        case 0xcf:
            v.editable = !p;
            return 1;
        case 0xc5:
            v.limit = p;
            return 1;
        case 0x435:
            v.limit = arg;
            return 1;
        case 0x443:
            v.backgroundColor = Ink((uint32_t)arg);
            return 1;
        case 0x444: {
            if (!arg) return 0;
            NSColor *color = Ink(((const uint32_t *)arg)[5]);
            if (p == 1 && sel.length) [v.textStorage addAttribute:NSForegroundColorAttributeName value:color range:sel];
            else if (p != 1)
                v.textColor = color;
            return 1;
        }
        case 0x1501:
            v.hint = CRWide((const uint16_t *)arg);
            v.needsDisplay = YES;
            return 1;
        case 0xb:
            if (p) v.needsDisplay = YES;
            return 1;
        case 0xcd:
            [v.undoManager removeAllActionsWithTarget:v];
            return 1;
        case 0xd3:
        case 0x452:
            return 1;
        default:
            return 0;
    }
}
