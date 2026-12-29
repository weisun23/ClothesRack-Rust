// 原生 H.264 / AAC 封装。主时间轴为 100 ns，音频以 48 kHz 样本数累计，暂停时不推进时钟。
#import "Rack.h"
#import <AVFoundation/AVFoundation.h>
#import <CoreImage/CoreImage.h>
#import <sys/stat.h>
#import <unistd.h>

static const int32_t ticks = 10000000;
static const int rate = 48000;
static int64_t Tick(CMTime t) {
    return CMTIME_IS_NUMERIC(t) ? CMTimeConvertScale(t, ticks, kCMTimeRoundingMethod_RoundHalfAwayFromZero).value : 0;
}
@interface CRMovie : NSObject
@property (nonatomic, strong) AVAssetWriter *writer;
@property (nonatomic, strong) AVAssetWriterInput *video, *sound;
@property (nonatomic, strong) AVAssetWriterInputPixelBufferAdaptor *adaptor;
@property (nonatomic, strong) NSURL *url, *finalURL;
@property int64_t written, last;
@property dev_t device;
@property ino_t inode;
@property int width, height;
@property CMAudioFormatDescriptionRef format;
@end
@implementation CRMovie
- (void)dealloc {
    if (_format) CFRelease(_format);
    if (_url) [NSFileManager.defaultManager removeItemAtURL:_url error:NULL];
}
@end
static BOOL CanWrite(CRMovie *movie, AVAssetWriterInput *input) {
    double until = CACurrentMediaTime() + 5;
    while (movie.writer.status == AVAssetWriterStatusWriting && !input.readyForMoreMediaData &&
           CACurrentMediaTime() < until)
        [NSThread sleepForTimeInterval:.002];
    return movie.writer.status == AVAssetWriterStatusWriting && input.readyForMoreMediaData;
}
static BOOL AudioInput(CRMovie *movie) {
    NSDictionary *settings = @{
        AVFormatIDKey : @(kAudioFormatMPEG4AAC),
        AVSampleRateKey : @(rate),
        AVNumberOfChannelsKey : @2,
        AVEncoderBitRateKey : @128000
    };
    AudioStreamBasicDescription asbd = {.mSampleRate = rate,
                                        .mFormatID = kAudioFormatLinearPCM,
                                        .mFormatFlags = kAudioFormatFlagIsSignedInteger | kAudioFormatFlagIsPacked,
                                        .mBytesPerPacket = 4,
                                        .mFramesPerPacket = 1,
                                        .mBytesPerFrame = 4,
                                        .mChannelsPerFrame = 2,
                                        .mBitsPerChannel = 16};
    CMAudioFormatDescriptionRef f = NULL;
    if (CMAudioFormatDescriptionCreate(kCFAllocatorDefault, &asbd, 0, NULL, 0, NULL, NULL, &f)) return NO;
    movie.format = f;
    movie.sound = [AVAssetWriterInput assetWriterInputWithMediaType:AVMediaTypeAudio
                                                     outputSettings:settings
                                                   sourceFormatHint:f];
    movie.sound.expectsMediaDataInRealTime = YES;
    if (![movie.writer canAddInput:movie.sound]) return NO;
    [movie.writer addInput:movie.sound];
    return YES;
}
void *cr_movie_open(const char *path, int32_t w, int32_t h, uint32_t fps, bool sound) {
    @autoreleasepool {
        struct stat st;
        if (!path || lstat(path, &st) || !S_ISREG(st.st_mode) || st.st_nlink != 1 || st.st_size != 0 ||
            st.st_uid != geteuid() || w < 32 || h < 32 || w > 16384 || h > 16384 || (int64_t)w * h > 80000000 ||
            ((w | h) & 1) || !fps || fps > 240)
            return NULL;
        CRMovie *m = [CRMovie new];
        m.device = st.st_dev;
        m.inode = st.st_ino;
        m.width = w;
        m.height = h;
        m.finalURL = [NSURL fileURLWithFileSystemRepresentation:path isDirectory:NO relativeToURL:nil];
        NSString *name = [NSString stringWithFormat:@".rack-output-%@.mp4", NSUUID.UUID.UUIDString];
        m.url = [m.finalURL.URLByDeletingLastPathComponent URLByAppendingPathComponent:name];
        m.writer = [[AVAssetWriter alloc] initWithURL:m.url fileType:AVFileTypeMPEG4 error:NULL];
        NSInteger bitrate = MIN(40000000, MAX(450000, (int64_t)w * h * fps / 6));
        NSDictionary *compression = @{
            AVVideoAverageBitRateKey : @(bitrate),
            AVVideoExpectedSourceFrameRateKey : @(fps),
            AVVideoMaxKeyFrameIntervalKey : @(fps * 2),
            AVVideoAllowFrameReorderingKey : @NO
        };
        NSDictionary *settings = @{
            AVVideoCodecKey : AVVideoCodecTypeH264,
            AVVideoWidthKey : @(w),
            AVVideoHeightKey : @(h),
            AVVideoCompressionPropertiesKey : compression
        };
        if (!m.writer || ![m.writer canApplyOutputSettings:settings forMediaType:AVMediaTypeVideo]) return NULL;
        m.video = [AVAssetWriterInput assetWriterInputWithMediaType:AVMediaTypeVideo outputSettings:settings];
        m.video.expectsMediaDataInRealTime = YES;
        if (![m.writer canAddInput:m.video]) return NULL;
        [m.writer addInput:m.video];
        if (sound && !AudioInput(m)) return NULL;
        NSDictionary *attrs = @{
            (__bridge id)kCVPixelBufferPixelFormatTypeKey : @(kCVPixelFormatType_32BGRA),
            (__bridge id)kCVPixelBufferWidthKey : @(w),
            (__bridge id)kCVPixelBufferHeightKey : @(h),
            (__bridge id)kCVPixelBufferIOSurfacePropertiesKey : @{}
        };
        m.adaptor = [AVAssetWriterInputPixelBufferAdaptor assetWriterInputPixelBufferAdaptorWithAssetWriterInput:m.video
                                                                                     sourcePixelBufferAttributes:attrs];
        if (![m.writer startWriting]) return NULL;
        [m.writer startSessionAtSourceTime:kCMTimeZero];
        return (__bridge_retained void *)m;
    }
}
static CVPixelBufferRef BlankFrame(CRMovie *m) CF_RETURNS_RETAINED;
static CVPixelBufferRef BlankFrame(CRMovie *m) {
    CVPixelBufferRef buffer = NULL;
    if (!m.adaptor.pixelBufferPool ||
        CVPixelBufferPoolCreatePixelBuffer(NULL, m.adaptor.pixelBufferPool, &buffer) != kCVReturnSuccess)
        return NULL;
    return buffer;
}
static BOOL Output(CRMovie *m, CVPixelBufferRef img, int64_t at, int64_t duration) {
    if (at < 0 || duration <= 0 || !CanWrite(m, m.video)) return NO;
    if (![m.adaptor appendPixelBuffer:img withPresentationTime:CMTimeMake(at, ticks)]) return NO;
    m.last = MAX(m.last, at + duration);
    return YES;
}
bool cr_movie_frame(void *writer, const uint32_t *bytes, int32_t w, int32_t h, int64_t at, int64_t duration) {
    @autoreleasepool {
        CRMovie *m = (__bridge CRMovie *)writer;
        if (m.width != w || m.height != h || !bytes) return false;
        CVPixelBufferRef buffer = BlankFrame(m);
        if (!buffer) return false;
        BOOL ok = CVPixelBufferLockBaseAddress(buffer, 0) == kCVReturnSuccess;
        if (ok) {
            uint8_t *dest = CVPixelBufferGetBaseAddress(buffer);
            size_t row = CVPixelBufferGetBytesPerRow(buffer);
            for (size_t y = 0; y < h; y++)
                memcpy(dest + y * row, bytes + (size_t)w * y, (size_t)w * 4);
            CVPixelBufferUnlockBaseAddress(buffer, 0);
            ok = Output(m, buffer, at, duration);
        }
        CVPixelBufferRelease(buffer);
        return ok;
    }
}
static BOOL PCM(CRMovie *m, const int16_t *pcm, size_t frames) {
    if (!m.sound || !frames || !CanWrite(m, m.sound)) return NO;
    CMBlockBufferRef block = NULL;
    OSStatus result = CMBlockBufferCreateWithMemoryBlock(kCFAllocatorDefault, NULL, frames * 4, kCFAllocatorDefault,
                                                         NULL, 0, frames * 4, 0, &block);
    if (result != noErr) return NO;
    result = CMBlockBufferReplaceDataBytes(pcm, block, 0, frames * 4);
    CMSampleBufferRef sample = NULL;
    if (!result)
        result = CMAudioSampleBufferCreateReadyWithPacketDescriptions(kCFAllocatorDefault, block, m.format, frames,
                                                                      CMTimeMake(m.written, rate), NULL, &sample);
    CFRelease(block);
    if (result || !sample) return NO;
    BOOL ok = [m.sound appendSampleBuffer:sample];
    CFRelease(sample);
    if (ok) m.written += frames;
    return ok;
}
int32_t cr_movie_audio(void *writer, int64_t until) {
    @autoreleasepool {
        CRMovie *m = (__bridge CRMovie *)writer;
        if (!m.sound || until < 0) return -1;
        int64_t end = until * rate / ticks;
        int peak = 0;
        while (m.written < end) {
            size_t count = MIN(4096, end - m.written);
            int16_t pcm[8192] = {0};
            int level = CRTesting ? 0 : CRAudioBlock(pcm, count);
            if (level < 0 || !PCM(m, pcm, count)) return -1;
            peak = MAX(peak, level);
        }
        return peak;
    }
}
bool cr_movie_close(void *writer, bool finish) {
    @autoreleasepool {
        CRMovie *m = CFBridgingRelease(writer);
        if (!finish || !m.last || m.writer.status != AVAssetWriterStatusWriting) {
            if (m.writer.status == AVAssetWriterStatusWriting) [m.writer cancelWriting];
            return false;
        }
        [m.writer endSessionAtSourceTime:CMTimeMake(m.last, ticks)];
        [m.video markAsFinished];
        [m.sound markAsFinished];
        dispatch_semaphore_t complete = dispatch_semaphore_create(0);
        [m.writer finishWritingWithCompletionHandler:^{
            dispatch_semaphore_signal(complete);
        }];
        if (!CRCallOnMainAndWait(complete, 50) || m.writer.status != AVAssetWriterStatusCompleted) return false;
        // 仅替换本轮新建且仍为空的占位文件，最后覆盖用户目标文件由共享控制器再次核对。
        struct stat st;
        const char *target = m.finalURL.fileSystemRepresentation;
        if (lstat(target, &st) || st.st_dev != m.device || st.st_ino != m.inode || st.st_size || st.st_nlink != 1)
            return false;
        if (rename(m.url.fileSystemRepresentation, target) != 0) return false;
        m.url = nil;
        return true;
    }
}
static AVURLAsset *MovieAsset(const char *file) {
    if (!file || !cr_local_file(file)) return nil;
    NSURL *url = [NSURL fileURLWithFileSystemRepresentation:file isDirectory:NO relativeToURL:nil];
    return [AVURLAsset URLAssetWithURL:url options:@{AVURLAssetPreferPreciseDurationAndTimingKey : @YES}];
}
CRBytes cr_movie_still(const char *file, int64_t at, int64_t *length) {
    @autoreleasepool {
        AVAsset *asset = MovieAsset(file);
        int64_t duration = Tick(asset.duration);
        if (!duration || !asset) return (CRBytes){0};
        AVAssetImageGenerator *gen = [AVAssetImageGenerator assetImageGeneratorWithAsset:asset];
        gen.appliesPreferredTrackTransform = YES;
        gen.requestedTimeToleranceAfter = CMTimeMake(1, 30);
        gen.requestedTimeToleranceBefore = CMTimeMake(1, 4);
        CMTime t = CMTimeMake(MAX(0, MIN(at, duration - 1)), ticks);
        CGImageRef frame = [gen copyCGImageAtTime:t actualTime:NULL error:NULL];
        if (!frame) return (CRBytes){0};
        *length = duration;
        CRBytes bytes = CRData(CRImageData(frame, 0, 100));
        CGImageRelease(frame);
        return bytes;
    }
}
bool cr_movie_times(const char *file, int64_t *picture, int64_t *sound) {
    @autoreleasepool {
        if (!CRTesting) return false;
        AVAsset *asset = MovieAsset(file);
        AVAssetTrack *video = [asset tracksWithMediaType:AVMediaTypeVideo].firstObject;
        AVAssetTrack *audio = [asset tracksWithMediaType:AVMediaTypeAudio].firstObject;
        if (!video || !audio) return false;
        *picture = Tick(video.timeRange.duration);
        *sound = Tick(audio.timeRange.duration);
        return true;
    }
}

// 多区间逐段解码，保留原始帧的展示时间。遮挡先在原图坐标合成，再裁剪，避免边缘泄露。
static CGRect Rectangle(NSArray *row) {
    if (![row isKindOfClass:NSArray.class] || row.count != 4) return CGRectZero;
    return CGRectMake([row[0] intValue], [row[1] intValue], [row[2] intValue], [row[3] intValue]);
}
static BOOL Render(CRMovie *movie, CIContext *context, CMSampleBufferRef sample, CGAffineTransform transform,
                   CGRect crop, NSArray *masks, int64_t time, int64_t duration) {
    CVImageBufferRef frame = CMSampleBufferGetImageBuffer(sample);
    if (!frame) return NO;
    CIImage *src = [[CIImage imageWithCVPixelBuffer:frame] imageByApplyingTransform:transform];
    CGRect extent = src.extent;
    src = [src imageByApplyingTransform:CGAffineTransformMakeTranslation(-extent.origin.x, -extent.origin.y)];
    if (!CGRectContainsRect(src.extent, crop)) return NO;
    for (NSArray *row in masks) {
        CGRect rect = Rectangle(row);
        rect.origin.y = extent.size.height - CGRectGetMaxY(rect);
        if (CGRectIsEmpty(rect)) continue;
        CIImage *solid = [[CIImage imageWithColor:CIColor.blackColor] imageByCroppingToRect:rect];
        src = [solid imageByCompositingOverImage:src];
    }
    crop.origin.y = extent.size.height - CGRectGetMaxY(crop);
    CIImage *out = [[src imageByCroppingToRect:crop]
        imageByApplyingTransform:CGAffineTransformMakeTranslation(-crop.origin.x, -crop.origin.y)];
    CVPixelBufferRef buffer = BlankFrame(movie);
    if (!buffer) return NO;
    [context render:out toCVPixelBuffer:buffer];
    BOOL ok = Output(movie, buffer, time, duration);
    CVPixelBufferRelease(buffer);
    return ok;
}
static BOOL Silence(CRMovie *movie, int64_t target, const void *stop) {
    int16_t zeros[8192] = {0};
    while (movie.written < target) {
        if (cr_cut_cancelled(stop) || !PCM(movie, zeros, MIN(target - movie.written, 4096))) return NO;
    }
    return YES;
}
static BOOL CopySound(CRMovie *m, CMSampleBufferRef sample, int64_t origin, int64_t to, const void *stop) {
    CMBlockBufferRef block = CMSampleBufferGetDataBuffer(sample);
    if (!block) return NO;
    int64_t start =
        (int64_t)llround((Tick(CMSampleBufferGetPresentationTimeStamp(sample)) + origin) * (double)rate / ticks);
    int64_t frames = CMBlockBufferGetDataLength(block) / 4;
    int64_t offset = MAX(0, m.written - start), n = MIN(frames, to - start) - offset;
    if (n <= 0) return YES;
    if (n > rate * 8 || !Silence(m, MIN(start, to), stop)) return NO;
    NSMutableData *data = [NSMutableData dataWithLength:n * 4];
    if (CMBlockBufferCopyDataBytes(block, offset * 4, n * 4, data.mutableBytes) != kCMBlockBufferNoErr) return NO;
    return PCM(m, data.bytes, n);
}
static NSInteger ExportRange(CRMovie *movie, AVAsset *asset, AVAssetTrack *video, AVAssetTrack *sound,
                             CIContext *context, int64_t a, int64_t b, int64_t dst, CGRect crop, NSArray *masks,
                             const void *stop) {
    AVAssetReader *reader = [[AVAssetReader alloc] initWithAsset:asset error:NULL];
    reader.timeRange = CMTimeRangeMake(CMTimeMake(a, ticks), CMTimeMake(b - a, ticks));
    NSDictionary *pixel = @{
        (__bridge id)kCVPixelBufferPixelFormatTypeKey : @(kCVPixelFormatType_32BGRA),
        (__bridge id)kCVPixelBufferIOSurfacePropertiesKey : @{}
    };
    AVAssetReaderTrackOutput *frames = [[AVAssetReaderTrackOutput alloc] initWithTrack:video outputSettings:pixel];
    frames.alwaysCopiesSampleData = NO;
    if (![reader canAddOutput:frames]) return 0;
    [reader addOutput:frames];
    AVAssetReaderTrackOutput *audio = nil;
    if (sound) {
        NSDictionary *pcm = @{
            AVFormatIDKey : @(kAudioFormatLinearPCM),
            AVSampleRateKey : @(rate),
            AVNumberOfChannelsKey : @2,
            AVLinearPCMBitDepthKey : @16,
            AVLinearPCMIsFloatKey : @NO,
            AVLinearPCMIsBigEndianKey : @NO,
            AVLinearPCMIsNonInterleaved : @NO
        };
        audio = [[AVAssetReaderTrackOutput alloc] initWithTrack:sound outputSettings:pcm];
        if (![reader canAddOutput:audio]) return 0;
        [reader addOutput:audio];
    }
    if (![reader startReading]) return 0;
    NSInteger count = 0;
    int64_t end = (dst + b - a) * rate / ticks, step = ticks / MAX(1, (int)round(video.nominalFrameRate));
    CGAffineTransform transform = video.preferredTransform;
    BOOL ok = YES;
    while (!cr_cut_cancelled(stop)) {
        @autoreleasepool {
            CMSampleBufferRef sample = [frames copyNextSampleBuffer];
            if (!sample) break;
            int64_t at = Tick(CMSampleBufferGetPresentationTimeStamp(sample)),
                    duration = Tick(CMSampleBufferGetDuration(sample));
            if (duration <= 0) duration = step;
            int64_t begin = MAX(a, at), finish = MIN(b, at + duration);
            if (begin < finish) {
                ok = Render(movie, context, sample, transform, crop, masks, dst + begin - a, finish - begin);
                if (ok) count++;
            }
            CFRelease(sample);
            if (!ok) break;
            if (audio) {
                int64_t until = MIN(end, (dst + finish - a) * rate / ticks);
                while (movie.written < until && !cr_cut_cancelled(stop)) {
                    CMSampleBufferRef part = [audio copyNextSampleBuffer];
                    if (!part) {
                        ok = Silence(movie, until, stop);
                        break;
                    }
                    ok = CopySound(movie, part, dst - a, end, stop);
                    CFRelease(part);
                    if (!ok) break;
                }
                if (!ok) break;
            }
        }
    }
    if (ok && audio && !cr_cut_cancelled(stop)) {
        while (movie.written < end && !cr_cut_cancelled(stop)) {
            CMSampleBufferRef part = [audio copyNextSampleBuffer];
            if (!part) {
                ok = Silence(movie, end, stop);
                break;
            }
            ok = CopySound(movie, part, dst - a, end, stop);
            CFRelease(part);
            if (!ok) break;
        }
    }
    if (reader.status == AVAssetReaderStatusFailed) ok = NO;
    if (reader.status == AVAssetReaderStatusReading) [reader cancelReading];
    return ok && !cr_cut_cancelled(stop) ? count : 0;
}
int32_t cr_movie_trim(const char *src, const char *dest, const uint8_t *plan, size_t n, const void *stop) {
    @autoreleasepool {
        if (!plan || n > 32768 || cr_cut_cancelled(stop)) return 0;
        NSDictionary *data = [NSJSONSerialization JSONObjectWithData:[NSData dataWithBytes:plan length:n]
                                                             options:0
                                                               error:NULL];
        NSArray *ranges = data[@"ranges"], *masks = data[@"masks"];
        if (!ranges.count || ranges.count > 32 || masks.count > 32) return 0;
        AVAsset *asset = MovieAsset(src);
        AVAssetTrack *video = [asset tracksWithMediaType:AVMediaTypeVideo].firstObject;
        AVAssetTrack *audio = [asset tracksWithMediaType:AVMediaTypeAudio].firstObject;
        if (!video) return 0;
        CGRect full = CGRectApplyAffineTransform((CGRect){CGPointZero, video.naturalSize}, video.preferredTransform);
        full.origin = CGPointZero;
        CGRect crop = Rectangle(data[@"crop"]);
        if (data[@"crop"] == NSNull.null)
            crop = CGRectMake(0, 0, (int)full.size.width & ~1, (int)full.size.height & ~1);
        if (!CGRectContainsRect(full, crop) || crop.size.width < 32 || crop.size.height < 32) return 0;
        int fps = MIN(240, MAX(1, (int)round(video.nominalFrameRate)));
        void *handle = cr_movie_open(dest, (int)crop.size.width, (int)crop.size.height, fps, audio != nil);
        if (!handle) return 0;
        CRMovie *movie = (__bridge CRMovie *)handle;
        CIContext *context = [CIContext contextWithOptions:@{kCIContextCacheIntermediates : @NO}];
        int64_t dst = 0, last = 0, total = Tick(asset.duration);
        int32_t count = 0;
        BOOL ok = YES;
        for (NSArray *pair in ranges) {
            int64_t a = [pair[0] longLongValue], b = [pair[1] longLongValue];
            if (a < last || b > total || b <= a || cr_cut_cancelled(stop)) {
                ok = NO;
                break;
            }
            NSInteger got = ExportRange(movie, asset, video, audio, context, a, b, dst, crop, masks, stop);
            if (got <= 0 || got > INT32_MAX - count) {
                ok = NO;
                break;
            }
            count += (int32_t)got;
            dst += b - a;
            last = b;
        }
        return cr_movie_close(handle, ok && count > 0 && !cr_cut_cancelled(stop)) ? count : 0;
    }
}
