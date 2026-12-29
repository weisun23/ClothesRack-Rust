// 翻译凭据只存入当前用户钥匙串。翻译请求禁止重定向，更新下载只允许 GitHub 的 HTTPS 资源域名。
#import "Rack.h"
#import <Security/Security.h>
#import <unistd.h>

static NSMutableDictionary *KeyEntry(const char *service) {
    return [@{
        (__bridge id)kSecClass : (__bridge id)kSecClassGenericPassword,
        (__bridge id)kSecAttrService : @"org.clothesrack.translation",
        (__bridge id)kSecAttrAccount : CRString(service),
        (__bridge id)kSecAttrSynchronizable : @NO
    } mutableCopy];
}
bool cr_set_key(const char *service, const char *key) {
    @autoreleasepool {
        if (CRTesting || !service || !key || strlen(key) > 2048) return false;
        NSMutableDictionary *query = KeyEntry(service);
        if (!*key) {
            OSStatus r = SecItemDelete((__bridge CFDictionaryRef)query);
            return r == errSecSuccess || r == errSecItemNotFound;
        }
        NSData *data = [NSData dataWithBytes:key length:strlen(key)];
        NSDictionary *fields = @{
            (__bridge id)kSecValueData : data,
            (__bridge id)kSecAttrAccessible : (__bridge id)kSecAttrAccessibleWhenUnlockedThisDeviceOnly
        };
        OSStatus r = SecItemUpdate((__bridge CFDictionaryRef)query, (__bridge CFDictionaryRef)fields);
        if (r == errSecItemNotFound) {
            [query addEntriesFromDictionary:fields];
            r = SecItemAdd((__bridge CFDictionaryRef)query, NULL);
        }
        return r == errSecSuccess;
    }
}
static BOOL Authorized(NSMutableURLRequest *request, const char *service) {
    if (CRTesting) return NO;
    NSMutableDictionary *query = KeyEntry(service);
    query[(__bridge id)kSecReturnData] = @YES;
    CFTypeRef found = NULL;
    OSStatus r = SecItemCopyMatching((__bridge CFDictionaryRef)query, &found);
    if (r == errSecItemNotFound) return YES;
    if (r != errSecSuccess || !found) return NO;
    NSData *data = CFBridgingRelease(found);
    if (!data.length || data.length > 2048) return NO;
    for (NSUInteger i = 0; i < data.length; i++) {
        uint8_t byte = ((const uint8_t *)data.bytes)[i];
        if (byte < 0x21 || byte > 0x7e) return NO;
    }
    NSString *key = [[NSString alloc] initWithData:data encoding:NSASCIIStringEncoding];
    if (!key.length) return NO;
    [request setValue:[@"Bearer " stringByAppendingString:key] forHTTPHeaderField:@"Authorization"];
    return YES;
}
static BOOL ReleaseURL(NSURL *url) {
    if (![url.scheme.lowercaseString isEqualToString:@"https"] || url.user || url.password ||
        (url.port && url.port.intValue != 443))
        return NO;
    return [@[
        @"github.com", @"api.github.com", @"objects.githubusercontent.com", @"github-releases.githubusercontent.com",
        @"release-assets.githubusercontent.com"
    ] containsObject:url.host.lowercaseString];
}
@interface CRRequest : NSObject <NSURLSessionDataDelegate>
@property BOOL download;
@property NSUInteger limit;
@property NSInteger code;
@property NSUInteger redirects;
@property (nonatomic, copy) NSString *range;
@property (nonatomic, strong) NSMutableData *data;
@property (nonatomic, strong) dispatch_semaphore_t signal;
@end
@implementation CRRequest
- (void)URLSession:(NSURLSession *)session
                          task:(NSURLSessionTask *)task
    willPerformHTTPRedirection:(NSHTTPURLResponse *)response
                    newRequest:(NSURLRequest *)request
             completionHandler:(void (^)(NSURLRequest *))completion {
    self.code = response.statusCode;
    if (!self.download || !ReleaseURL(request.URL) || ++self.redirects > 5) {
        completion(nil);
        return;
    }
    NSMutableURLRequest *next = [request mutableCopy];
    if (self.range) [next setValue:self.range forHTTPHeaderField:@"Range"];
    completion(next);
}
- (void)URLSession:(NSURLSession *)session
              dataTask:(NSURLSessionDataTask *)task
    didReceiveResponse:(NSURLResponse *)response
     completionHandler:(void (^)(NSURLSessionResponseDisposition))completion {
    if (![response isKindOfClass:NSHTTPURLResponse.class]) {
        completion(NSURLSessionResponseCancel);
        return;
    }
    NSHTTPURLResponse *r = (NSHTTPURLResponse *)response;
    self.code = r.statusCode;
    if (self.code != 200 && !(self.download && self.range && self.code == 206)) {
        completion(NSURLSessionResponseCancel);
        return;
    }
    if (response.expectedContentLength > (int64_t)self.limit) {
        completion(NSURLSessionResponseCancel);
        return;
    }
    completion(NSURLSessionResponseAllow);
}
- (void)URLSession:(NSURLSession *)session dataTask:(NSURLSessionDataTask *)task didReceiveData:(NSData *)data {
    if (data.length > self.limit - self.data.length) {
        self.data = nil;
        [task cancel];
        return;
    }
    [self.data appendData:data];
}
- (void)URLSession:(NSURLSession *)session task:(NSURLSessionTask *)task didCompleteWithError:(NSError *)error {
    if (error) self.data = nil;
    dispatch_semaphore_signal(self.signal);
}
@end
static BOOL Request(NSMutableURLRequest *req, CRRequest *client, const void *stop) {
    if (client.download ? cr_fetch_stop(stop) : cr_should_stop(stop)) return NO;
    client.data = [NSMutableData data];
    client.signal = dispatch_semaphore_create(0);
    NSURLSessionConfiguration *cfg = NSURLSessionConfiguration.ephemeralSessionConfiguration;
    cfg.URLCache = nil;
    cfg.HTTPCookieStorage = nil;
    cfg.URLCredentialStorage = nil;
    cfg.HTTPShouldSetCookies = NO;
    cfg.timeoutIntervalForRequest = 30;
    cfg.timeoutIntervalForResource = client.download ? 90 : 45;
    cfg.requestCachePolicy = NSURLRequestReloadIgnoringLocalCacheData;
    if ([@[ @"localhost", @"127.0.0.1" ] containsObject:req.URL.host.lowercaseString]) {
        cfg.connectionProxyDictionary =
            @{@"HTTPEnable" : @NO,
              @"HTTPSEnable" : @NO,
              @"SOCKSEnable" : @NO,
              @"ProxyAutoConfigEnable" : @NO};
    }
    [req setValue:@"ClothesRack/macOS" forHTTPHeaderField:@"User-Agent"];
    NSURLSession *session = [NSURLSession sessionWithConfiguration:cfg delegate:client delegateQueue:nil];
    NSURLSessionDataTask *task = [session dataTaskWithRequest:req];
    [task resume];
    BOOL canceled = NO;
    double end = CACurrentMediaTime() + cfg.timeoutIntervalForResource + 4;
    while (dispatch_semaphore_wait(client.signal, dispatch_time(DISPATCH_TIME_NOW, 80 * NSEC_PER_MSEC))) {
        if (CACurrentMediaTime() > end) {
            [session invalidateAndCancel];
            return NO;
        }
        if (!canceled && (client.download ? cr_fetch_stop(stop) : cr_should_stop(stop))) {
            canceled = YES;
            [task cancel];
        }
    }
    [session finishTasksAndInvalidate];
    return !canceled && client.data.length > 0;
}
CRBytes cr_translate(const char *service, const char *url, const uint8_t *body, size_t n, const void *stop,
                     int32_t *status) {
    @autoreleasepool {
        NSURL *endpoint = [NSURL URLWithString:CRString(url)];
        BOOL local = [@[ @"localhost", @"127.0.0.1" ] containsObject:endpoint.host.lowercaseString];
        if (!endpoint.host.length ||
            (![endpoint.scheme isEqualToString:@"https"] && !(local && [endpoint.scheme isEqualToString:@"http"])) ||
            endpoint.user || endpoint.password || !n || n > 1024 * 1024 || cr_should_stop(stop))
            return (CRBytes){0};
        NSMutableURLRequest *request = [NSMutableURLRequest requestWithURL:endpoint];
        request.HTTPMethod = @"POST";
        request.HTTPBody = [NSData dataWithBytes:body length:n];
        [request setValue:@"application/json" forHTTPHeaderField:@"Content-Type"];
        if (!Authorized(request, service)) return (CRBytes){0};
        CRRequest *client = [CRRequest new];
        client.limit = 2 * 1024 * 1024;
        BOOL success = Request(request, client, stop);
        *status = client.code >= 300 ? (int)client.code : 0;
        return success && client.code == 200 ? CRData(client.data) : (CRBytes){0};
    }
}
CRBytes cr_fetch(const char *url, uint64_t start, uint64_t end, uint64_t full, const void *stop) {
    @autoreleasepool {
        NSURL *target = [NSURL URLWithString:CRString(url)];
        if (!ReleaseURL(target) || full > 192 * 1024 * 1024 || (full && (end < start || end >= full)))
            return (CRBytes){0};
        NSMutableURLRequest *request = [NSMutableURLRequest requestWithURL:target];
        CRRequest *client = [CRRequest new];
        client.download = YES;
        client.limit = full ?: 12 * 1024 * 1024;
        if (full) {
            client.range =
                [NSString stringWithFormat:@"bytes=%llu-%llu", (unsigned long long)start, (unsigned long long)end];
            [request setValue:client.range forHTTPHeaderField:@"Range"];
            [request setValue:@"identity" forHTTPHeaderField:@"Accept-Encoding"];
        }
        if (!Request(request, client, stop)) return (CRBytes){0};
        if (full && client.data.length != (client.code == 206 ? end - start + 1 : full)) return (CRBytes){0};
        return CRData(client.data);
    }
}

// 本机临时签名只能证明应用未被改动，不能代替开发者身份证书。
int32_t cr_signed(const char *path) {
    @autoreleasepool {
        NSString *item = CRString(path);
        if (!item.isAbsolutePath) return -1;
        SecStaticCodeRef code = NULL;
        OSStatus rc =
            SecStaticCodeCreateWithPath((__bridge CFURLRef)[NSURL fileURLWithPath:item], kSecCSDefaultFlags, &code);
        if (rc == errSecCSUnsigned) return 0;
        if (rc != errSecSuccess || !code) return -1;
        rc = SecStaticCodeCheckValidity(code, kSecCSCheckAllArchitectures | kSecCSStrictValidate, NULL);
        if (rc != errSecSuccess) {
            CFRelease(code);
            return rc == errSecCSUnsigned ? 0 : -1;
        }
        CFDictionaryRef info = NULL;
        rc = SecCodeCopySigningInformation(code, kSecCSSigningInformation, &info);
        CFRelease(code);
        if (rc != errSecSuccess || !info) return -1;
        NSDictionary *attributes = CFBridgingRelease(info);
        NSArray *certificates = attributes[(__bridge id)kSecCodeInfoCertificates];
        return certificates.count ? 1 : 0;
    }
}
static BOOL DiskImage(NSArray<NSString *> *args) {
    NSTask *task = [NSTask new];
    task.executableURL = [NSURL fileURLWithPath:@"/usr/bin/hdiutil"];
    task.arguments = args;
    task.standardOutput = NSFileHandle.fileHandleWithNullDevice;
    task.standardError = NSFileHandle.fileHandleWithNullDevice;
    task.standardInput = NSFileHandle.fileHandleWithNullDevice;
    if (![task launchAndReturnError:NULL]) return NO;
    double end = CACurrentMediaTime() + 60;
    while (task.running && CACurrentMediaTime() < end)
        [NSThread sleepForTimeInterval:.05];
    if (task.running) {
        [task terminate];
        return NO;
    }
    return task.terminationStatus == 0;
}
bool cr_install(const char *path, const char *version, bool commit) {
    @autoreleasepool {
        NSString *file = CRString(path);
        if (!file.isAbsolutePath || ![file.pathExtension.lowercaseString isEqualToString:@"dmg"] ||
            !cr_local_file(path))
            return false;
        if (commit) return !CRTesting && [NSWorkspace.sharedWorkspace openURL:[NSURL fileURLWithPath:file]];
        if (!version || (!CRTesting && !cr_quarantine(path))) return false;
        NSFileManager *fm = NSFileManager.defaultManager;
        NSString *mount = [NSTemporaryDirectory() stringByAppendingPathComponent:NSUUID.UUID.UUIDString];
        if (![fm createDirectoryAtPath:mount
                withIntermediateDirectories:NO
                                 attributes:@{
                                     NSFilePosixPermissions : @0700
                                 }
                                      error:NULL])
            return false;
        if (!DiskImage(@[ @"attach", @"-readonly", @"-nobrowse", @"-noautoopen", @"-mountpoint", mount, file ])) {
            rmdir(mount.fileSystemRepresentation);
            return false;
        }
        NSString *app = [mount stringByAppendingPathComponent:@"ClothesRack.app"];
        NSString *plist = [app stringByAppendingPathComponent:@"Contents/Info.plist"];
        NSDictionary *keys = [NSDictionary dictionaryWithContentsOfURL:[NSURL fileURLWithPath:plist] error:NULL];
        BOOL valid = [app.stringByResolvingSymlinksInPath
                         isEqualToString:[mount.stringByResolvingSymlinksInPath
                                             stringByAppendingPathComponent:@"ClothesRack.app"]] &&
                     [keys[@"CFBundleIdentifier"] isEqualToString:@"io.github.weisun23.ClothesRack"] &&
                     [keys[@"CFBundleShortVersionString"] isEqualToString:CRString(version)] &&
                     [keys[@"CFBundleExecutable"] isEqualToString:@"ClothesRack"];
        if (valid) {
            SecStaticCodeRef code = NULL;
            valid = SecStaticCodeCreateWithPath((__bridge CFURLRef)[NSURL fileURLWithPath:app], kSecCSDefaultFlags,
                                                &code) == 0;
            if (valid)
                valid = SecStaticCodeCheckValidity(code, kSecCSCheckAllArchitectures | kSecCSStrictValidate, NULL) ==
                        errSecSuccess;
            if (code) CFRelease(code);
        }
        BOOL detached = DiskImage(@[ @"detach", mount ]);
        if (detached) rmdir(mount.fileSystemRepresentation);
        return valid && detached;
    }
}
