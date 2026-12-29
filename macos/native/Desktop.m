// 坐标约定：共享逻辑使用以主屏左上角为起点的物理像素，AppKit 使用左下角原点与点。
#import "Rack.h"
#import <Carbon/Carbon.h>
#import <IOKit/ps/IOPowerSources.h>
#import <IOKit/ps/IOPSKeys.h>
#import <ServiceManagement/ServiceManagement.h>
#import <mach/mach.h>
#import <sys/file.h>
#import <sys/stat.h>
#import <sys/xattr.h>
#import <unistd.h>

static CGDirectDisplayID CRId(NSScreen *screen) {
    return [screen.deviceDescription[@"NSScreenNumber"] unsignedIntValue];
}
static CGFloat MainHeight(void) {
    return NSScreen.screens.firstObject.frame.size.height;
}
static NSScreen *Display(CGDirectDisplayID ident) {
    for (NSScreen *s in NSScreen.screens)
        if (CRId(s) == ident) return s;
    return NSScreen.screens.firstObject;
}
CGFloat CRDisplayScale(CGDirectDisplayID d) {
    if (NSThread.isMainThread) return MAX(1, Display(d).backingScaleFactor);
    CGDisplayModeRef m = CGDisplayCopyDisplayMode(d);
    if (!m) return 1;
    CGFloat v = (CGFloat)CGDisplayModeGetPixelWidth(m) / MAX(1, CGDisplayModeGetWidth(m));
    CGDisplayModeRelease(m);
    return MAX(1, v);
}
// 虚拟桌面按主屏的缩放建立原点。相邻屏幕用各自缩放计算像素尺寸。
CRRect CRScreenPixels(CGDirectDisplayID d) {
    CGRect f = CGDisplayBounds(d);
    CGFloat k = CRDisplayScale(d), main = CRDisplayScale(CGMainDisplayID());
    CGFloat x = f.origin.x < 0 ? f.origin.x * k : f.origin.x * main;
    CGFloat y = f.origin.y < 0 ? f.origin.y * k : f.origin.y * main;
    return CRBounds(CGRectMake(x, y, f.size.width * k, f.size.height * k));
}
CGDirectDisplayID CRDisplayForRect(CRRect r) {
    CGDirectDisplayID ids[32];
    uint32_t n = 0;
    CGGetActiveDisplayList(32, ids, &n);
    CGDirectDisplayID selected = CGMainDisplayID();
    CGFloat best = CGFLOAT_MAX;
    CGPoint pt = CGPointMake(r.x + r.w * .5, r.y + r.h * .5);
    for (uint32_t i = 0; i < n; i++) {
        CGRect b = CRBox(CRScreenPixels(ids[i]));
        if (CGRectContainsPoint(b, pt)) return ids[i];
        CGFloat d = hypot(CGRectGetMidX(b) - pt.x, CGRectGetMidY(b) - pt.y);
        if (d < best) {
            selected = ids[i];
            best = d;
        }
    }
    return selected;
}
CRRect CRQuartzToPixels(CGRect r) {
    CGDirectDisplayID idList[1];
    uint32_t n = 0;
    CGGetDisplaysWithPoint(CGPointMake(CGRectGetMidX(r), CGRectGetMidY(r)), 1, idList, &n);
    CGDirectDisplayID disp = n ? idList[0] : CGMainDisplayID();
    CGRect origin = CGDisplayBounds(disp);
    CRRect p = CRScreenPixels(disp);
    CGFloat k = CRDisplayScale(disp);
    return CRBounds(CGRectMake(p.x + (r.origin.x - origin.origin.x) * k, p.y + (r.origin.y - origin.origin.y) * k,
                               r.size.width * k, r.size.height * k));
}
CGPoint CRPixelToQuartz(CGPoint p) {
    CGDirectDisplayID d = CRDisplayForRect((CRRect){(int)p.x, (int)p.y, 0, 0});
    CRRect b = CRScreenPixels(d);
    CGPoint origin = CGDisplayBounds(d).origin;
    CGFloat k = CRDisplayScale(d);
    return CGPointMake(origin.x + (p.x - b.x) / k, origin.y + (p.y - b.y) / k);
}
NSRect CRWindowRect(CRRect r) {
    CGDirectDisplayID d = CRDisplayForRect(r);
    CGFloat k = CRDisplayScale(d);
    CRRect base = CRScreenPixels(d);
    CGPoint origin = CGDisplayBounds(d).origin;
    return NSMakeRect(origin.x + (r.x - base.x) / k, MainHeight() - origin.y - (r.y - base.y + r.h) / k, r.w / k,
                      r.h / k);
}
CRRect CRPixelRect(NSRect frame) {
    return CRQuartzToPixels(
        CGRectMake(frame.origin.x, MainHeight() - NSMaxY(frame), frame.size.width, frame.size.height));
}
void cr_cursor_at(int32_t *x, int32_t *y) {
    @autoreleasepool {
        CGEventRef e = CGEventCreate(NULL);
        CGPoint pos = e ? CGEventGetLocation(e) : CGPointZero;
        if (e) CFRelease(e);
        CRRect p = CRQuartzToPixels((CGRect){pos, CGSizeZero});
        *x = p.x;
        *y = p.y;
    }
}
CRRect cr_screen(int32_t x, int32_t y, bool work, float *scale, uint32_t *ident, uint32_t *hz) {
    CGDirectDisplayID d = CRDisplayForRect((CRRect){x, y, 0, 0});
    if (ident) *ident = d;
    if (scale) *scale = (float)CRDisplayScale(d);
    if (hz) *hz = MAX(1, Display(d).maximumFramesPerSecond);
    if (work && NSThread.isMainThread) return CRPixelRect(Display(d).visibleFrame);
    return CRScreenPixels(d);
}
bool cr_display(size_t n, CRRect *area, uint32_t *ident) {
    if (n >= NSScreen.screens.count) return false;
    *ident = CRId(NSScreen.screens[n]);
    *area = CRScreenPixels(*ident);
    return true;
}
static NSArray *WindowInfo(void) {
    return CFBridgingRelease(CGWindowListCopyWindowInfo(
               kCGWindowListOptionOnScreenOnly | kCGWindowListExcludeDesktopElements, kCGNullWindowID))
               ?: @[];
}
static CRRect Bounds(NSDictionary *window) {
    CGRect b = CGRectZero;
    if (!CGRectMakeWithDictionaryRepresentation((__bridge CFDictionaryRef)window[(__bridge NSString *)kCGWindowBounds],
                                                &b))
        return (CRRect){0};
    return CRQuartzToPixels(b);
}
static bool Candidate(NSDictionary *row) {
    return [row[(__bridge NSString *)kCGWindowOwnerPID] intValue] != getpid() &&
           [row[(__bridge NSString *)kCGWindowLayer] integerValue] == 0 &&
           [row[(__bridge NSString *)kCGWindowAlpha] doubleValue] > 0;
}
// 低位为一的标识仅代表系统窗口编号，不是对象地址，不能用于读取或派发原生对象。
static void *CRWindowHandle(NSDictionary *row) {
    uintptr_t wid = [row[(__bridge NSString *)kCGWindowNumber] unsignedIntValue];
    return wid ? (void *)((wid << 1) | 1) : NULL;
}
NSDictionary *CRExternal(void *h) {
    if (!((uintptr_t)h & 1)) return nil;
    CGWindowID ident = (CGWindowID)((uintptr_t)h >> 1);
    NSArray *info = CFBridgingRelease(CGWindowListCopyWindowInfo(kCGWindowListOptionIncludingWindow, ident));
    return info.firstObject;
}
CRRect CRExternalRect(void *h) {
    NSDictionary *d = CRExternal(h);
    return d ? Bounds(d) : (CRRect){0};
}
void *CRFront(void) {
    @autoreleasepool {
        pid_t pid = NSWorkspace.sharedWorkspace.frontmostApplication.processIdentifier;
        if (pid == getpid()) return NSThread.isMainThread ? (__bridge void *)NSApp.keyWindow : NULL;
        for (NSDictionary *row in WindowInfo()) {
            if ([row[(__bridge NSString *)kCGWindowOwnerPID] intValue] == pid && Candidate(row))
                return CRWindowHandle(row);
        }
        return NULL;
    }
}
pid_t CRWindowPID(void *h) {
    if (!h) return 0;
    if (!((uintptr_t)h & 1)) return getpid();
    return [CRExternal(h)[(__bridge NSString *)kCGWindowOwnerPID] intValue];
}
CRBytes cr_app(void *h) {
    @autoreleasepool {
        pid_t pid = CRWindowPID(h);
        if (pid <= 0) return (CRBytes){0};
        NSRunningApplication *app = [NSRunningApplication runningApplicationWithProcessIdentifier:pid];
        return CRText(app.bundleURL.lastPathComponent.stringByDeletingPathExtension ?: app.localizedName);
    }
}
CRBytes cr_candidates(CRRect screen) {
    @autoreleasepool {
        NSMutableArray *result = [NSMutableArray array];
        for (NSDictionary *window in WindowInfo()) {
            if (!Candidate(window)) continue;
            CGRect box = CGRectIntersection(CRBox(screen), CRBox(Bounds(window)));
            if (CGRectIsNull(box) || box.size.width < 32 || box.size.height < 20) continue;
            CRRect b = CRBounds(box);
            [result addObject:@[
                @((uintptr_t)CRWindowHandle(window)), @(b.x - screen.x), @(b.y - screen.y), @(b.w), @(b.h)
            ]];
            if (result.count >= 512) break;
        }
        return CRJSON(result);
    }
}
CRBytes cr_regions(size_t window, CRRect screen, int32_t x, int32_t y, bool scroll) {
    @autoreleasepool {
        if (!AXIsProcessTrusted()) return (CRBytes){0};
        pid_t pid = CRWindowPID((void *)window);
        if (!pid || pid == getpid()) return (CRBytes){0};
        CGPoint p = CRPixelToQuartz(CGPointMake(screen.x + x, screen.y + y));
        AXUIElementRef app = AXUIElementCreateApplication(pid), el = NULL;
        if (!app) return (CRBytes){0};
        AXUIElementSetMessagingTimeout(app, .11f);
        AXUIElementCopyElementAtPosition(app, p.x, p.y, &el);
        CFRelease(app);
        NSMutableArray *list = [NSMutableArray array];
        double until = CACurrentMediaTime() + .40;
        for (int i = 0; el && i < 12 && CACurrentMediaTime() < until; i++) {
            AXUIElementSetMessagingTimeout(el, .07f);
            CFTypeRef position = NULL, size = NULL, parent = NULL;
            BOOL useful = YES;
            if (scroll) {
                // 长截图只考虑可滚动的容器，排除行内文字、按钮和整个窗口的标题栏。
                CFTypeRef role = NULL;
                AXUIElementCopyAttributeValue(el, kAXRoleAttribute, &role);
                useful = role && [@[ @"AXScrollArea", @"AXWebArea", @"AXTable", @"AXOutline", @"AXList", @"AXTextArea" ]
                                     containsObject:(__bridge id)role];
                if (role) CFRelease(role);
            }
            if (useful) {
                AXUIElementCopyAttributeValue(el, kAXPositionAttribute, &position);
                AXUIElementCopyAttributeValue(el, kAXSizeAttribute, &size);
            }
            CGPoint at;
            CGSize dim;
            if (position && size && CFGetTypeID(position) == AXValueGetTypeID() &&
                CFGetTypeID(size) == AXValueGetTypeID() && AXValueGetValue(position, kAXValueCGPointType, &at) &&
                AXValueGetValue(size, kAXValueCGSizeType, &dim) && isfinite(dim.width) && isfinite(dim.height) &&
                dim.width > 0 && dim.width < 65536 && dim.height > 0 && dim.height < 65536) {
                CRRect b = CRQuartzToPixels((CGRect){at, dim});
                [list addObject:@[ @(b.x - screen.x), @(b.y - screen.y), @(b.w), @(b.h) ]];
            }
            if (position) CFRelease(position);
            if (size) CFRelease(size);
            AXUIElementCopyAttributeValue(el, kAXParentAttribute, &parent);
            CFRelease(el);
            if (parent && CFGetTypeID(parent) != AXUIElementGetTypeID()) {
                CFRelease(parent);
                parent = NULL;
            }
            el = (AXUIElementRef)parent;
        }
        if (el) CFRelease(el);
        return CRJSON(list);
    }
}
void *cr_target(CRRect area) {
    @autoreleasepool {
        if (area.w < 1 || area.h < 1) return NULL;
        CGRect inside = CGRectInset(CRBox(area), MIN(10, area.w / 4), MIN(10, area.h / 4));
        for (NSDictionary *window in WindowInfo()) {
            if (!Candidate(window)) continue;
            CGRect b = CRBox(Bounds(window));
            if (!CGRectIntersectsRect(b, inside)) continue;
            return CGRectContainsRect(b, inside) ? CRWindowHandle(window) : NULL;
        }
        return NULL;
    }
}
bool cr_scroll(void *h, int32_t x, int32_t y) {
    @autoreleasepool {
        if (!AXIsProcessTrusted() || cr_target((CRRect){x - 1, y - 1, 2, 2}) != h) return false;
        pid_t pid = CRWindowPID(h);
        if (pid <= 0 || pid == getpid()) return false;
        CGEventRef e = CGEventCreateScrollWheelEvent(NULL, kCGScrollEventUnitPixel, 1, -94);
        if (!e) return false;
        CGEventSetLocation(e, CRPixelToQuartz(CGPointMake(x, y)));
        CGEventPostToPid(pid, e);
        CFRelease(e);
        return true;
    }
}
int32_t cr_login(int32_t change) {
    @autoreleasepool {
        if (CRTesting) return 0;
        SMAppService *s = SMAppService.mainAppService;
        NSError *error = nil;
        if (change == 1 && s.status != SMAppServiceStatusEnabled && ![s registerAndReturnError:&error]) return -1;
        if (change == 0 && s.status == SMAppServiceStatusEnabled && ![s unregisterAndReturnError:&error]) return -1;
        return s.status == SMAppServiceStatusEnabled ? 1 : s.status == SMAppServiceStatusRequiresApproval ? 2 : 0;
    }
}
bool CRExternalPower(void) {
    if (NSProcessInfo.processInfo.lowPowerModeEnabled) return false;
    CFTypeRef info = IOPSCopyPowerSourcesInfo();
    if (!info) return false;
    CFStringRef type = IOPSGetProvidingPowerSourceType(info);
    bool ac = type && CFEqual(type, CFSTR(kIOPSACPowerValue));
    CFRelease(info);
    return ac;
}
void cr_memory(size_t *resident, size_t *privateBytes) {
    task_vm_info_data_t info = {0};
    mach_msg_type_number_t size = TASK_VM_INFO_COUNT;
    if (task_info(mach_task_self(), TASK_VM_INFO, (task_info_t)&info, &size) == KERN_SUCCESS) {
        *resident = (size_t)info.resident_size / 1024;
        *privateBytes = (size_t)info.phys_footprint / 1024;
    }
}
bool cr_local_file(const char *path) {
    @autoreleasepool {
        struct stat st;
        if (lstat(path, &st) != 0 || S_ISLNK(st.st_mode)) return false;
#ifdef SF_DATALESS
        if (st.st_flags & SF_DATALESS) return false;
#endif
        NSURL *url = [NSURL fileURLWithFileSystemRepresentation:path isDirectory:S_ISDIR(st.st_mode) relativeToURL:nil];
        NSNumber *cloud = nil;
        if ([url getResourceValue:&cloud forKey:NSURLIsUbiquitousItemKey error:NULL] && cloud.boolValue) {
            NSString *status = nil;
            if (![url getResourceValue:&status forKey:NSURLUbiquitousItemDownloadingStatusKey error:NULL] ||
                ![status isEqualToString:NSURLUbiquitousItemDownloadingStatusCurrent])
                return false;
        }
        return true;
    }
}
bool cr_quarantine(const char *path) {
    @autoreleasepool {
        NSURL *file = [NSURL fileURLWithFileSystemRepresentation:path isDirectory:NO relativeToURL:nil];
        NSDictionary *attrs = @{
            (__bridge NSString *)kLSQuarantineAgentNameKey : @"ClothesRack",
            (__bridge NSString *)kLSQuarantineTypeKey : (__bridge NSString *)kLSQuarantineTypeOtherDownload,
            (__bridge NSString *)kLSQuarantineTimeStampKey : [NSDate date]
        };
        if (![file setResourceValue:attrs forKey:NSURLQuarantinePropertiesKey error:NULL]) return false;
        return getxattr(path, "com.apple.quarantine", NULL, 0, 0, XATTR_NOFOLLOW) > 0;
    }
}
