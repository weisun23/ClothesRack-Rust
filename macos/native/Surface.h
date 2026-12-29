// 挂件画布与原生拖放共享同一个 AppKit 视图。
#import "Rack.h"

@interface CRSurface : NSView
@property (nonatomic, strong) NSTrackingArea *tracking;
@property (nonatomic, strong) NSData *pixels;
@property int imageWidth;
@property BOOL skipHoles;
@property CGFloat wheel;
@end
