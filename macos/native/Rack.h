// Rust 与 AppKit 只交换整数句柄、固定宽度的几何和独立拥有的字节副本。
#pragma once
#import <Cocoa/Cocoa.h>
#import <QuartzCore/QuartzCore.h>
#import <ApplicationServices/ApplicationServices.h>
#import <ImageIO/ImageIO.h>
#import <UniformTypeIdentifiers/UniformTypeIdentifiers.h>
#include <stdbool.h>
#include <stdint.h>
#include <stdlib.h>
#include <string.h>

typedef struct {
    int32_t x, y, w, h;
} CRRect;
typedef struct {
    float x, y;
} CRPoint;
typedef struct {
    uint8_t *data;
    size_t len;
} CRBytes;
typedef struct {
    uintptr_t h;
    uint32_t kind;
    uintptr_t key;
    intptr_t detail;
    int32_t x, y;
    uint32_t flags;
} CREvent;
_Static_assert(sizeof(CREvent) == 48, "事件布局与 Rust 不一致");
static inline NSString *CRString(const char *s) {
    return s ? [NSString stringWithUTF8String:s] ?: @"" : @"";
}
static inline NSString *CRWide(const uint16_t *v) {
    if (!v) return @"";
    NSUInteger n = 0;
    while (v[n])
        ++n;
    return [NSString stringWithCharacters:v length:n];
}
static inline CRBytes CRData(NSData *data) {
    if (!data) return (CRBytes){0};
    uint8_t *bytes = malloc(MAX(data.length, 1));
    if (!bytes) return (CRBytes){0};
    if (data.length) memcpy(bytes, data.bytes, data.length);
    return (CRBytes){bytes, data.length};
}
static inline CRBytes CRText(NSString *str) {
    return CRData([str dataUsingEncoding:NSUTF8StringEncoding]);
}
static inline CRBytes CRJSON(id obj) {
    return obj ? CRData([NSJSONSerialization dataWithJSONObject:obj options:0 error:NULL]) : (CRBytes){0};
}
static inline CGRect CRBox(CRRect r) {
    return CGRectMake(r.x, r.y, r.w, r.h);
}
static inline CRRect CRBounds(CGRect r) {
    return (CRRect){(int)round(r.origin.x), (int)round(r.origin.y), (int)round(r.size.width),
                    (int)round(r.size.height)};
}
static inline CGRect CRNativeRect(CRRect r, CGFloat k) {
    return CGRectMake(r.x / k, r.y / k, r.w / k, r.h / k);
}

enum {
    CRShut = 0x8003,
    CRReclip = 0x8004,
    CRDisplay = 0x8006,
    CRDrop = 0x8007,
    CRCancel = 0x8008,
    CRTray = 0x800a,
    CRToggle = 0x8014,
    CROver = 0x8021,
    CRShotOutside = 0x8023,
    CRInactive = 0x8024,
    CRSize = 0x8025,
    CRActive = 0x8026,
    CRRedraw = 0x8065,
    CREdited = 0x8066,
    CRClose = 0x8067,
    CRQuit = 0x80c7,
    CRClipboard = 0x80c8,
    CRFiles = 0x80c9,
    CRTimer = 0x113,
    CRHotkey = 0x312,
    CRKeyDown = 0x100,
    CRKeyUp = 0x101,
    CRMouseMove = 0x200,
    CRDown = 0x201,
    CRUp = 0x202,
    CRDouble = 0x203,
    CRRightDown = 0x204,
    CRRightUp = 0x205,
    CRMiddleDown = 0x207,
    CRMiddleUp = 0x208,
    CRWheel = 0x20a,
    CRLeave = 0x2a3
};
extern bool cr_drop_allowed(int32_t x, int32_t y, bool release);
extern bool cr_fetch_stop(const void *stop);
extern bool cr_cut_cancelled(const void *stop);
extern bool cr_should_stop(const void *stop);
extern NSRect CRWindowRect(CRRect r);
extern CRRect CRPixelRect(NSRect rect);
extern NSDictionary *CRExternal(void *h);
extern CRRect CRExternalRect(void *h);
extern void *CRFront(void);
extern pid_t CRWindowPID(void *h);
extern bool CRExternalPower(void);
extern bool CRTesting;
extern void *CRMainWindow;
extern void *CRClipboardOwner;
extern void CRDrainMenuPool(void);
extern void CRCheckClipboard(void);
extern bool CRReceiveKey(uint32_t hotkey);
extern void CRQueue(CREvent event);
extern uint32_t CRVirtualKey(unsigned short key);
extern CGDirectDisplayID CRDisplayForRect(CRRect r);
extern CGFloat CRDisplayScale(CGDirectDisplayID display);
extern CRRect CRScreenPixels(CGDirectDisplayID display);
extern CRRect CRQuartzToPixels(CGRect rect);
extern CGPoint CRPixelToQuartz(CGPoint pixel);
extern void CRColor(CGContextRef c, uint32_t color, bool stroke);
extern NSData *CRImageData(CGImageRef image, int kind, int quality);
extern CGImageRef CRCreateImage(const uint32_t *pixels, int w, int h) CF_RETURNS_RETAINED;
extern NSWindow *CRWindowForHandle(void *h);
extern void *CRHandle(id obj);
extern id CRObject(void *h);
extern void CRKeyEvent(id target, NSEvent *event, uint32_t kind);
extern void CRApplyEditStyle(NSWindow *window, bool dark);
extern void CRRemoveEdits(NSWindow *window);
extern void CRRemember(id obj);
extern void CRForget(void *h);
extern NSScrollView *CRScroller(void *h);
extern void CRListenDrag(NSView *v, NSEvent *event);
extern bool CRCallOnMainAndWait(dispatch_semaphore_t signal, double seconds);

bool cr_login_launch(void);
bool cr_start(bool verify);
int32_t cr_singleton(const char *root, size_t action);
bool cr_event(CREvent *out, double wait);
bool cr_pop(void *h, uint32_t kind, CREvent *out);
void cr_send(void *h, uint32_t kind, size_t key, intptr_t data);
void cr_pump_done(void);
void *cr_window(const char *label, CRRect r, uint32_t style, int32_t kind);
void *cr_edit(void *h, CRRect r, bool multi, bool visible, bool readonly, size_t tag);
void cr_dispose(void *h);
void cr_show(void *h, int32_t mode);
void cr_set(void *h, int32_t op, intptr_t v);
intptr_t cr_get(void *h, int32_t op);
CRRect cr_pos(void *h, bool normal);
bool cr_move(void *h, CRRect r, uint32_t flags);
void cr_corner(void *h, int32_t radius);
bool cr_content(void *h, void *ctx);
bool cr_timer(void *h, size_t ident, uint32_t ms);
bool cr_key(void *h, int32_t ident, uint32_t flags, uint32_t key);
bool cr_state(int32_t key);
int32_t cr_get_text(void *h, uint16_t *data, int32_t n);
void cr_set_text(void *h, const uint16_t *s);
intptr_t cr_edit_command(void *h, uint32_t cmd, size_t p, intptr_t v);
int32_t cr_edit_font(void *h, int32_t size, bool mono);
void *cr_current(int32_t what);
bool cr_combo(void *h, int32_t op);
void cr_cursor_at(int32_t *x, int32_t *y);
CRRect cr_screen(int32_t x, int32_t y, bool work, float *scale, uint32_t *ident, uint32_t *hz);
bool cr_display(size_t n, CRRect *area, uint32_t *ident);
CRBytes cr_candidates(CRRect screen);
CRBytes cr_regions(size_t window, CRRect screen, int32_t x, int32_t y, bool scroll);
void *cr_target(CRRect area);
bool cr_scroll(void *h, int32_t x, int32_t y);
void *cr_menu(void);
void cr_option(void *menu, uint32_t ident, const char *label, bool checked, void *child);
uint32_t cr_popup(void *owner, void *menu);
int32_t cr_alert(const char *title, const char *body, uint32_t flags);
CRBytes cr_dialog(const char *title, const char *body, uint32_t flags, bool *copy);
CRBytes cr_pick(int32_t mode, const char *ext);
int64_t cr_tint(uint32_t initial);
bool cr_open(const char *name, int32_t operation);
bool cr_status(void *h, bool add);
CRBytes cr_app(void *h);
CRBytes cr_path(int32_t kind);
uint32_t cr_clip_count(void);
uint32_t cr_clip_flags(void);
CRBytes cr_clip_read(int32_t kind);
bool cr_clip_write(void *h, int32_t kind, const uint8_t *p, size_t n, const char *file, uint32_t seq);
void cr_clip_watch(void *h, bool on);
void cr_shot(void *h, bool on);
void *cr_focus_target(void *window);
bool cr_paste(void *window, void *target);
void cr_counts(uint32_t *a, uint32_t *b);
bool cr_verify_line(void *h);
bool cr_verify_color_key(void *h, bool shift);
bool cr_verify_key(void *h, size_t key, bool command);
void cr_select_first(void *h);
bool cr_verify_status(bool click, bool regular);
bool cr_verify_cancel(void);
bool cr_verify_pin_menu(void *menu);
bool cr_verify_delivery(void *win, const uint8_t *json, size_t n, int32_t x, int32_t y, bool commit);
bool cr_delivery_pending(void);
bool cr_verify_hotkey(void);
bool cr_verify_drop(void *h, const char *file);
bool cr_verify_window(void *h, const char *path);
void *cr_context(uint32_t *src, int32_t w, int32_t h);
void cr_release_context(void *ctx);
void cr_transform(void *ctx, float scale, int32_t shift, int32_t angle, int32_t x, int32_t y);
void cr_smooth(void *ctx, bool on);
void cr_shape(void *ctx, int32_t kind, CRRect r, float rad, uint32_t color);
void cr_line(void *ctx, const CRPoint *pts, size_t n, float width, uint32_t c, size_t style, bool fill);
void cr_text(void *ctx, const char *label, CRRect rect, int32_t size, uint32_t c, bool bold, bool center);
void cr_blit(void *ctx, void *src, CRRect part, CRRect dst, CRRect clip);
bool cr_present(void *win, void *ctx, CRRect r, uint8_t alpha);
CRBytes cr_decode(const uint8_t *p, size_t n, uint64_t max, int32_t max_side, CRRect *r, size_t frame);
CRBytes cr_gif(const uint8_t *p, size_t n);
CRBytes cr_encode(void *ctx, int32_t kind, uint32_t quality);
CRBytes cr_icon(const char *path);
bool cr_print(void *win, void *ctx);
bool cr_snapshot_region(CRRect area, uint32_t *p);
CRBytes cr_cursor(int32_t *x, int32_t *y);
CRBytes cr_chinese(const char *s, bool traditional);
CRBytes cr_pdf(const char *s, size_t page, size_t *count);
CRBytes cr_ocr(const uint32_t *pixels, int32_t w, int32_t h);
bool cr_set_key(const char *service, const char *key);
CRBytes cr_translate(const char *service, const char *url, const uint8_t *body, size_t len, const void *stop,
                     int32_t *status);
bool cr_quarantine(const char *path);
bool cr_local_file(const char *path);
bool cr_record_access(bool mic, bool keys);
int CRAudioBlock(int16_t *pcm, size_t frames);
bool cr_record_open(CRRect area, size_t key, uint32_t fps, bool system, bool mic);
void cr_record_close(void);
bool cr_record_frame(size_t key, CRRect area, uint32_t *pixels);
bool cr_record_audio(bool active);
void *cr_movie_open(const char *path, int32_t w, int32_t h, uint32_t fps, bool sound);
bool cr_movie_frame(void *writer, const uint32_t *bytes, int32_t w, int32_t h, int64_t at, int64_t duration);
int32_t cr_movie_audio(void *writer, int64_t until);
bool cr_movie_close(void *writer, bool finish);
bool cr_movie_times(const char *file, int64_t *picture, int64_t *sound);
CRBytes cr_movie_still(const char *file, int64_t at, int64_t *length);
int32_t cr_movie_trim(const char *src, const char *dest, const uint8_t *plan, size_t n, const void *stop);
void cr_drop_target(void *h, bool enable);
bool cr_drag(const uint8_t *payload, size_t n, bool right, CRRect cancel, CRRect rack);
CRBytes cr_dropped(size_t token);
int32_t cr_login(int32_t change);
void cr_memory(size_t *resident, size_t *privateBytes);
CRBytes cr_fetch(const char *url, uint64_t start, uint64_t end, uint64_t full, const void *stop);
int32_t cr_signed(const char *path);
bool cr_install(const char *path, const char *version, bool commit);
