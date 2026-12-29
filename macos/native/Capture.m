// ScreenCaptureKit 只创建用户所选显示器或窗口的过滤器。窗口消失时停止，禁止退回全屏。
#import "Rack.h"
#import <ScreenCaptureKit/ScreenCaptureKit.h>
#import <AVFoundation/AVFoundation.h>
#import <CoreMedia/CoreMedia.h>
#import <unistd.h>

static SCShareableContent *Shareable(void) {
    if (CRTesting) return nil;
    if (!CGPreflightScreenCaptureAccess() && !CGRequestScreenCaptureAccess()) return nil;
    static SCShareableContent *cached;
    static double valid;
    if (NSThread.isMainThread && cached && valid > CACurrentMediaTime()) return cached;
    dispatch_semaphore_t ready = dispatch_semaphore_create(0);
    __block SCShareableContent *list;
    [SCShareableContent getShareableContentExcludingDesktopWindows:NO
                                               onScreenWindowsOnly:YES
                                                 completionHandler:^(SCShareableContent *items, NSError *error) {
                                                     list = items;
                                                     dispatch_semaphore_signal(ready);
                                                 }];
    if (!CRCallOnMainAndWait(ready, 8)) return nil;
    if (NSThread.isMainThread) {
        valid = CACurrentMediaTime() + .35;
        cached = list;
    }
    return list;
}
static SCContentFilter *Filter(CRRect area, uintptr_t key, SCStreamConfiguration *cfg) {
    if (area.w <= 0 || area.h <= 0 || (int64_t)area.w * area.h > 80000000) return nil;
    SCShareableContent *all = Shareable();
    if (!all) return nil;
    cfg.width = area.w;
    cfg.height = area.h;
    cfg.pixelFormat = kCVPixelFormatType_32BGRA;
    cfg.showsCursor = NO;
    cfg.colorSpaceName = kCGColorSpaceSRGB;
    cfg.scalesToFit = YES;
    if (key) {
        if (!(key & 1)) return nil;
        pid_t pid = CRWindowPID((void *)key);
        if (pid <= 0 || pid == getpid()) return nil;
        for (SCWindow *window in all.windows) {
            if (window.windowID != (CGWindowID)(key >> 1) || window.owningApplication.processID != pid ||
                !window.isOnScreen)
                continue;
            cfg.ignoreShadowsSingleWindow = YES;
            return [[SCContentFilter alloc] initWithDesktopIndependentWindow:window];
        }
        return nil;
    }
    CGDirectDisplayID ident = CRDisplayForRect(area);
    CRRect bounds = CRScreenPixels(ident);
    if (!CGRectContainsRect(CRBox(bounds), CRBox(area))) return nil;
    CGFloat k = CRDisplayScale(ident);
    cfg.sourceRect = CGRectMake((area.x - bounds.x) / k, (area.y - bounds.y) / k, area.w / k, area.h / k);
    NSMutableArray *skip = [NSMutableArray array];
    for (SCRunningApplication *app in all.applications)
        if (app.processID == getpid()) [skip addObject:app];
    for (SCDisplay *display in all.displays)
        if (display.displayID == ident) {
            SCContentFilter *filter = [[SCContentFilter alloc] initWithDisplay:display
                                                         excludingApplications:skip
                                                              exceptingWindows:@[]];
            if (@available(macOS 14.2, *)) filter.includeMenuBar = YES;
            return filter;
        }
    return nil;
}
static BOOL CopyFrame(CVPixelBufferRef source, CRRect r, uint32_t *p) {
    if (!source || !p || CVPixelBufferGetWidth(source) != r.w || CVPixelBufferGetHeight(source) != r.h ||
        CVPixelBufferGetPixelFormatType(source) != kCVPixelFormatType_32BGRA)
        return NO;
    if (CVPixelBufferLockBaseAddress(source, kCVPixelBufferLock_ReadOnly) != kCVReturnSuccess) return NO;
    size_t row = CVPixelBufferGetBytesPerRow(source);
    const uint8_t *bytes = CVPixelBufferGetBaseAddress(source);
    BOOL ok = bytes && row >= (size_t)r.w * 4;
    if (ok) {
        if (row == (size_t)r.w * 4) memcpy(p, bytes, row * r.h);
        else
            for (size_t i = 0; i < r.h; i++)
                memcpy(p + i * r.w, bytes + i * row, (size_t)r.w * 4);
    }
    CVPixelBufferUnlockBaseAddress(source, kCVPixelBufferLock_ReadOnly);
    return ok;
}
bool cr_snapshot_region(CRRect area, uint32_t *pixels) {
    @autoreleasepool {
        SCStreamConfiguration *cfg = [SCStreamConfiguration new];
        SCContentFilter *filter = Filter(area, 0, cfg);
        if (!filter || !pixels) return false;
        dispatch_semaphore_t ready = dispatch_semaphore_create(0);
        __block id frame;
        [SCScreenshotManager captureSampleBufferWithFilter:filter
                                             configuration:cfg
                                         completionHandler:^(CMSampleBufferRef sample, NSError *error) {
                                             if (sample && !error)
                                                 frame = (__bridge id)CMSampleBufferGetImageBuffer(sample);
                                             dispatch_semaphore_signal(ready);
                                         }];
        return CRCallOnMainAndWait(ready, 5) && CopyFrame((__bridge CVPixelBufferRef)frame, area, pixels);
    }
}

@interface CRRecorder : NSObject <SCStreamOutput, SCStreamDelegate>
@property (nonatomic, strong) SCStream *stream;
@property (nonatomic, strong) AVAudioEngine *mic;
@property (nonatomic, strong) id latest;
@property (nonatomic, strong) NSMutableData *speaker, *voice;
@property (nonatomic, strong) dispatch_semaphore_t first;
@property BOOL active, failed, system, microphone;
@property CRRect area;
@property size_t key;
@property double began;
- (void)shutdown;
@end
static CRRecorder *current;

// 混音前统一采样率和声道。4 秒环形上限防止编码器堵塞无限积压。暂停立即清空，恢复后丢弃旧时间戳。
static float Level(const AudioBufferList *list, uint32_t index, uint32_t channel, BOOL floating) {
    const AudioBuffer *buf = &list->mBuffers[MIN(channel, list->mNumberBuffers - 1)];
    if (!buf->mNumberChannels || !buf->mData) return 0;
    size_t at =
        (size_t)index * buf->mNumberChannels + (list->mNumberBuffers > 1 ? 0 : MIN(channel, buf->mNumberChannels - 1));
    if (at >= buf->mDataByteSize / (floating ? 4 : 2)) return 0;
    float v = floating ? ((float *)buf->mData)[at] : ((int16_t *)buf->mData)[at] / 32768.f;
    return isfinite(v) ? fminf(1, fmaxf(-1, v)) : 0;
}
static void Samples(CRRecorder *rec, const AudioBufferList *list, const AudioStreamBasicDescription *fmt, size_t frames,
                    BOOL voice, double at) {
    if (!list || !fmt || !list->mNumberBuffers || !frames || frames > 192000 || !rec.active) return;
    BOOL floating = fmt->mFormatFlags & kAudioFormatFlagIsFloat;
    if (fmt->mFormatID != kAudioFormatLinearPCM || fmt->mSampleRate < 8000 || fmt->mSampleRate > 192000 ||
        (floating ? fmt->mBitsPerChannel != 32 : fmt->mBitsPerChannel != 16)) {
        rec.failed = YES;
        return;
    }
    size_t size = (size_t)llround(frames * 48000. / fmt->mSampleRate);
    if (!size || size > 192000) return;
    NSMutableData *chunk = [NSMutableData dataWithLength:size * 4];
    int16_t *result = chunk.mutableBytes;
    for (size_t i = 0; i < size; i++) {
        double pos = i * fmt->mSampleRate / 48000.;
        uint32_t a = (uint32_t)MIN((size_t)pos, frames - 1), b = (uint32_t)MIN(a + 1, frames - 1);
        float k = (float)(pos - a);
        for (uint32_t ch = 0; ch < 2; ch++) {
            float sample = Level(list, a, ch, floating) * (1 - k) + Level(list, b, ch, floating) * k;
            result[i * 2 + ch] = (int16_t)lrintf(sample * 32767.f);
        }
    }
    @synchronized(rec) {
        if (!rec.active || at < rec.began) return;
        NSMutableData *q = voice ? rec.voice : rec.speaker;
        if (q.length + chunk.length > 4 * 48000 * 4) {
            [q replaceBytesInRange:NSMakeRange(0, q.length + chunk.length - 4 * 48000 * 4) withBytes:NULL length:0];
        }
        [q appendData:chunk];
    }
}
@implementation CRRecorder
- (void)stream:(SCStream *)stream didStopWithError:(NSError *)error {
    self.failed = YES;
    dispatch_semaphore_signal(self.first);
}
- (void)stream:(SCStream *)stream didOutputSampleBuffer:(CMSampleBufferRef)sample ofType:(SCStreamOutputType)type {
    @autoreleasepool {
        if (!CMSampleBufferIsValid(sample) || self.failed) return;
        if (type == SCStreamOutputTypeScreen) {
            CVPixelBufferRef buffer = CMSampleBufferGetImageBuffer(sample);
            if (!buffer) return;
            NSArray *attachments = (__bridge NSArray *)CMSampleBufferGetSampleAttachmentsArray(sample, false);
            NSNumber *status = [attachments.firstObject objectForKey:SCStreamFrameInfoStatus];
            if (status && status.integerValue != SCFrameStatusComplete) {
                if (status.integerValue == SCFrameStatusStopped) self.failed = YES;
                return;
            }
            @synchronized(self) {
                BOOL first = self.latest == nil;
                self.latest = (__bridge id)buffer;
                if (first) dispatch_semaphore_signal(self.first);
            }
        } else if (type == SCStreamOutputTypeAudio && self.active && self.system) {
            const AudioStreamBasicDescription *format =
                CMAudioFormatDescriptionGetStreamBasicDescription(CMSampleBufferGetFormatDescription(sample));
            struct {
                AudioBufferList list;
                AudioBuffer spare[7];
            } storage = {0};
            CMBlockBufferRef block = NULL;
            OSStatus rc = CMSampleBufferGetAudioBufferListWithRetainedBlockBuffer(
                sample, NULL, &storage.list, sizeof(storage), kCFAllocatorDefault, kCFAllocatorDefault,
                kCMSampleBufferFlag_AudioBufferList_Assure16ByteAlignment, &block);
            if (rc == noErr) {
                double stamp = CMTimeGetSeconds(CMSampleBufferGetPresentationTimeStamp(sample));
                Samples(self, &storage.list, format, CMSampleBufferGetNumSamples(sample), NO, stamp);
            }
            if (block) CFRelease(block);
        }
    }
}
- (void)shutdown {
    self.active = NO;
    if (self.mic) {
        [self.mic stop];
        [self.mic.inputNode removeTapOnBus:0];
        self.mic = nil;
    }
    if (self.stream) {
        dispatch_semaphore_t stopped = dispatch_semaphore_create(0);
        [self.stream stopCaptureWithCompletionHandler:^(NSError *err) {
            dispatch_semaphore_signal(stopped);
        }];
        CRCallOnMainAndWait(stopped, 3);
        self.stream = nil;
    }
    @synchronized(self) {
        self.latest = nil;
        self.voice = nil;
        self.speaker = nil;
    }
}
@end

static BOOL StartMic(CRRecorder *rec) {
    if ([AVCaptureDevice authorizationStatusForMediaType:AVMediaTypeAudio] != AVAuthorizationStatusAuthorized)
        return NO;
    AVAudioEngine *engine = [AVAudioEngine new];
    AVAudioInputNode *input = engine.inputNode;
    AVAudioFormat *format = [input outputFormatForBus:0];
    if (!format.channelCount || format.sampleRate < 8000) return NO;
    __weak CRRecorder *weak = rec;
    [input installTapOnBus:0
                bufferSize:1024
                    format:format
                     block:^(AVAudioPCMBuffer *buffer, AVAudioTime *time) {
                         @autoreleasepool {
                             CRRecorder *r = weak;
                             if (!r || !r.active) return;
                             double at = time.isHostTimeValid ? [AVAudioTime secondsForHostTime:time.hostTime]
                                                              : CACurrentMediaTime();
                             Samples(r, buffer.audioBufferList, buffer.format.streamDescription, buffer.frameLength,
                                     YES, at);
                         }
                     }];
    rec.mic = engine;
    [engine prepare];
    return [engine startAndReturnError:NULL];
}
bool cr_record_access(bool mic, bool keys) {
    @autoreleasepool {
        if (CRTesting) return false;
        if (!CGPreflightScreenCaptureAccess() && !CGRequestScreenCaptureAccess()) return false;
        if (keys && !CGPreflightListenEventAccess() && !CGRequestListenEventAccess()) return false;
        if (!mic) return true;
        if ([AVCaptureDevice authorizationStatusForMediaType:AVMediaTypeAudio] == AVAuthorizationStatusNotDetermined) {
            dispatch_semaphore_t done = dispatch_semaphore_create(0);
            [AVCaptureDevice requestAccessForMediaType:AVMediaTypeAudio
                                     completionHandler:^(BOOL ok) {
                                         dispatch_semaphore_signal(done);
                                     }];
            if (!CRCallOnMainAndWait(done, 120)) return false;
        }
        return [AVCaptureDevice authorizationStatusForMediaType:AVMediaTypeAudio] == AVAuthorizationStatusAuthorized;
    }
}
bool cr_record_open(CRRect area, size_t key, uint32_t fps, bool system, bool mic) {
    @autoreleasepool {
        if (current || CRTesting || !fps || fps > 60) return false;
        SCStreamConfiguration *cfg = [SCStreamConfiguration new];
        SCContentFilter *filter = Filter(area, key, cfg);
        if (!filter) return false;
        cfg.minimumFrameInterval = CMTimeMake(1, fps);
        cfg.queueDepth = 4;
        cfg.capturesAudio = system;
        cfg.excludesCurrentProcessAudio = YES;
        cfg.sampleRate = 48000;
        cfg.channelCount = 2;
        // 使用原生流合成指针，避免后台线程读取 NSCursor 或将其他窗口的图像叠到选定窗口。
        cfg.showsCursor = YES;
        CRRecorder *r = [CRRecorder new];
        r.first = dispatch_semaphore_create(0);
        r.system = system;
        r.microphone = mic;
        r.key = key;
        r.area = area;
        r.speaker = [NSMutableData data];
        r.voice = [NSMutableData data];
        dispatch_queue_t screen = dispatch_queue_create("org.clothesrack.screen", DISPATCH_QUEUE_SERIAL);
        dispatch_queue_t sound = dispatch_queue_create("org.clothesrack.audio", DISPATCH_QUEUE_SERIAL);
        SCStream *stream = [[SCStream alloc] initWithFilter:filter configuration:cfg delegate:r];
        if (![stream addStreamOutput:r type:SCStreamOutputTypeScreen sampleHandlerQueue:screen error:NULL])
            return false;
        if (system && ![stream addStreamOutput:r type:SCStreamOutputTypeAudio sampleHandlerQueue:sound error:NULL])
            return false;
        r.stream = stream;
        dispatch_semaphore_t ready = dispatch_semaphore_create(0);
        __block BOOL success = NO;
        [stream startCaptureWithCompletionHandler:^(NSError *err) {
            success = err == nil;
            dispatch_semaphore_signal(ready);
        }];
        if (!CRCallOnMainAndWait(ready, 10) || !success || !CRCallOnMainAndWait(r.first, 6) || r.failed ||
            (mic && !StartMic(r))) {
            [r shutdown];
            return false;
        }
        current = r;
        return true;
    }
}
void cr_record_close(void) {
    @autoreleasepool {
        CRRecorder *rec = current;
        current = nil;
        [rec shutdown];
    }
}
bool cr_record_frame(size_t key, CRRect area, uint32_t *pixels) {
    @autoreleasepool {
        CRRecorder *r = current;
        if (!r || r.failed || r.key != key || area.w != r.area.w || area.h != r.area.h) return false;
        id frame;
        @synchronized(r) {
            frame = r.latest;
        }
        return CopyFrame((__bridge CVPixelBufferRef)frame, area, pixels);
    }
}
bool cr_record_audio(bool active) {
    @autoreleasepool {
        CRRecorder *r = current;
        if (!r || r.failed || (active && r.microphone && !r.mic.running)) return false;
        @synchronized(r) {
            r.active = NO;
            r.voice.length = 0;
            r.speaker.length = 0;
            r.began = CACurrentMediaTime();
            r.active = active;
        }
        return true;
    }
}
// 返回当前块的峰值百分比。缺失采样补静音，每块固定时长，避免两路输入互相等待。
int CRAudioBlock(int16_t *pcm, size_t frames) {
    CRRecorder *r = current;
    // 用户暂停后直接保存时，末帧仍需用等长静音收尾，不重新打开输入设备。
    if (!r) {
        memset(pcm, 0, frames * 4);
        return 0;
    }
    if (r.failed || (r.active && r.microphone && !r.mic.running)) return -1;
    size_t needed = frames * 4;
    int peak = 0;
    @synchronized(r) {
        const int16_t *a = r.speaker.bytes, *b = r.voice.bytes;
        size_t an = MIN(needed, r.speaker.length), bn = MIN(needed, r.voice.length);
        for (size_t i = 0; i < frames * 2; i++) {
            int x = i < an / 2 ? a[i] : 0, y = i < bn / 2 ? b[i] : 0;
            int sample = r.microphone && r.system ? (x + y) / 2 : x + y;
            pcm[i] = (int16_t)sample;
            peak = MAX(peak, abs(sample));
        }
        if (an) [r.speaker replaceBytesInRange:NSMakeRange(0, an) withBytes:NULL length:0];
        if (bn) [r.voice replaceBytesInRange:NSMakeRange(0, bn) withBytes:NULL length:0];
    }
    return (peak * 100 + 16384) / 32768;
}
