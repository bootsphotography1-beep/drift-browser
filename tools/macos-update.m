// Lets tests/update_mac.py ask the interface of floe and take pictures of its window.
// A question is a file <number>.ask in the folder FLOE_ASK, and the answer appears
// beside it as <number>.json.
#import "macos-probe.h"
#import <dlfcn.h>

static BOOL picture(NSString *path) {
    // An app may look at its own windows without asking for the whole screen.
    CGImageRef (*look)(CGRect, uint32_t, uint32_t, uint32_t) = dlsym(RTLD_DEFAULT, "CGWindowListCreateImage");
    __block BOOL done = NO;
    onMain(^{
        CGImageRef image = look ? look(CGRectNull, 1 << 3, (uint32_t)mainWindow.windowNumber, 1) : NULL;
        if (!image) return;
        NSBitmapImageRep *bits = [[NSBitmapImageRep alloc] initWithCGImage:image];
        done = [[bits representationUsingType:NSBitmapImageFileTypePNG properties:@{}] writeToFile:path atomically:YES];
        CGImageRelease(image);
    });
    return done;
}

static id answer(WKWebView *chrome, NSString *ask) {
    if ([ask hasPrefix:@"picture "]) return @(picture([ask substringFromIndex:8]));
    if ([ask isEqual:@"menu"]) {
        __block NSArray *titles;
        onMain(^{
            [NSApp.mainMenu.itemArray.firstObject.submenu update];
            titles = [NSApp.mainMenu.itemArray.firstObject.submenu.itemArray valueForKey:@"title"];
        });
        return titles;
    }
    if ([ask hasPrefix:@"pick "]) {
        onMain(^{
            NSMenu *menu = NSApp.mainMenu.itemArray.firstObject.submenu;
            [menu update];
            [menu performActionForItemAtIndex:[menu indexOfItemWithTitle:[ask substringFromIndex:5]]];
        });
        return @YES;
    }
    return js(chrome, ask);
}

__attribute__((constructor)) static void start(void) {
    NSString *folder = NSProcessInfo.processInfo.environment[@"FLOE_ASK"];
    if (!folder) return;
    // The tools that floe starts are no floe.
    unsetenv("DYLD_INSERT_LIBRARIES");
    whenReady(^(WKWebView *chrome) {
        // Only the isolated probe can press a button in a native modal window.
        onMain(^{
            NSTimer *timer = [NSTimer timerWithTimeInterval:0.15 repeats:YES block:^(NSTimer *t) {
                NSWindow *dialog = NSApp.modalWindow;
                if (!dialog) return;
                NSMutableArray *views = [NSMutableArray arrayWithObject:dialog.contentView];
                NSButton *allow = nil, *cancel = nil;
                BOOL named = NO;
                while (views.count) {
                    NSView *view = views.lastObject;
                    [views removeLastObject];
                    [views addObjectsFromArray:view.subviews];
                    if ([view isKindOfClass:NSTextField.class] && [[(NSTextField *)view stringValue] isEqual:@"Install floe 0.2.0?"]) named = YES;
                    if (![view isKindOfClass:NSButton.class]) continue;
                    NSButton *button = (NSButton *)view;
                    if ([button.title isEqual:@"Download and Install"]) allow = button;
                    if ([button.title isEqual:@"Cancel"]) cancel = button;
                }
                if (!named || !allow || !cancel) return;
                BOOL deny = [NSFileManager.defaultManager fileExistsAtPath:[folder stringByAppendingPathComponent:@"cancel"]];
                [@"" writeToFile:[folder stringByAppendingPathComponent:@"confirmed"] atomically:YES encoding:NSUTF8StringEncoding error:nil];
                [(deny ? cancel : allow) performClick:nil];
            }];
            [NSRunLoop.mainRunLoop addTimer:timer forMode:NSModalPanelRunLoopMode];
        });
        NSFileManager *files = NSFileManager.defaultManager;
        [@"" writeToFile:[folder stringByAppendingPathComponent:[NSString stringWithFormat:@"%d.up", getpid()]]
              atomically:YES encoding:NSUTF8StringEncoding error:nil];
        for (;; usleep(20000)) @autoreleasepool {
            for (NSString *name in [files contentsOfDirectoryAtPath:folder error:nil]) {
                if (![name.pathExtension isEqual:@"ask"]) continue;
                NSString *path = [folder stringByAppendingPathComponent:name];
                NSString *ask = [NSString stringWithContentsOfFile:path encoding:NSUTF8StringEncoding error:nil];
                [files removeItemAtPath:path error:nil];
                id found = answer(chrome, ask);
                NSData *json = [NSJSONSerialization dataWithJSONObject:@[found ?: NSNull.null] options:0 error:nil];
                [json writeToFile:[path.stringByDeletingPathExtension stringByAppendingPathExtension:@"json"] atomically:YES];
            }
        }
    });
}
