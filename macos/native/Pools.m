// Rust 持有主循环，AppKit 的临时对象需在每次分发完成后释放。这个文件单独使用手动引用计数。
#import <Foundation/Foundation.h>

void CRDrainMenuPool(void) {
    static NSAutoreleasePool *pool;
    [pool drain];
    pool = [[NSAutoreleasePool alloc] init];
}
