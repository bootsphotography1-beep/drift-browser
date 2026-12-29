// What the probes in this folder share: waiting, scripts, views and real presses.
#import <AppKit/AppKit.h>
#import <WebKit/WebKit.h>
#import <Security/Security.h>
#import <objc/runtime.h>

// floe keeps the key of its profile in the login Keychain. A probe has a home
// of its own without one, so it answers these calls itself and keeps the test key
// in that home, for a second start. The Keychain of whoever uses this Mac is never opened.
#pragma clang diagnostic push
#pragma clang diagnostic ignored "-Wdeprecated-declarations"
static NSString *secretFile(void) {
    return [NSProcessInfo.processInfo.environment[@"HOME"] stringByAppendingPathComponent:@"probe-secrets.plist"];
}
static NSMutableDictionary<NSString *, NSData *> *secrets(void) {
    static NSMutableDictionary *all; static dispatch_once_t once;
    dispatch_once(&once, ^{ all = [NSMutableDictionary dictionaryWithContentsOfFile:secretFile()] ?: [NSMutableDictionary new]; });
    return all;
}
static OSStatus keep(NSString *name, NSData *secret) {
    @synchronized (secrets()) {
        secrets()[name] = secret;
        return [secrets() writeToFile:secretFile() atomically:YES] ? errSecSuccess : errSecIO;
    }
}
static NSString *secretName(UInt32 s, const char *service, UInt32 a, const char *account) {
    return [NSString stringWithFormat:@"%.*s/%.*s", (int)s, service, (int)a, account];
}
static OSStatus probeDefault(SecPreferencesDomain domain, SecKeychainRef *keychain) {
    *keychain = (SecKeychainRef)CFBridgingRetain([NSMutableString stringWithString:@"probe"]);
    return errSecSuccess;
}
static OSStatus probeFind(CFTypeRef from, UInt32 s, const char *service, UInt32 a, const char *account,
                          UInt32 *length, void **data, SecKeychainItemRef *item) {
    @synchronized (secrets()) {
        NSString *name = secretName(s, service, a, account);
        NSData *secret = secrets()[name];
        if (!secret) return errSecItemNotFound;
        if (length) *length = (UInt32)secret.length;
        if (data) { *data = malloc(secret.length + 1); memcpy(*data, secret.bytes, secret.length); }
        if (item) *item = (SecKeychainItemRef)CFBridgingRetain([name mutableCopy]);
        return errSecSuccess;
    }
}
static OSStatus probeAdd(SecKeychainRef to, UInt32 s, const char *service, UInt32 a, const char *account,
                         UInt32 length, const void *data, SecKeychainItemRef *item) {
    return keep(secretName(s, service, a, account), [NSData dataWithBytes:data length:length]);
}
static OSStatus probeChange(SecKeychainItemRef item, const SecKeychainAttributeList *list, UInt32 length, const void *data) {
    return keep([(__bridge NSString *)item copy], [NSData dataWithBytes:data length:length]);
}
static OSStatus probeDelete(SecKeychainItemRef item) {
    return keep([(__bridge NSString *)item copy], nil);
}
static OSStatus probeFree(SecKeychainAttributeList *list, void *data) { free(data); return errSecSuccess; }
__attribute__((used, section("__DATA,__interpose"))) static const struct { const void *with, *instead; } keychain[] = {
    {probeDefault, SecKeychainCopyDomainDefault}, {probeFind, SecKeychainFindGenericPassword},
    {probeAdd, SecKeychainAddGenericPassword}, {probeChange, SecKeychainItemModifyAttributesAndData},
    {probeDelete, SecKeychainItemDelete}, {probeFree, SecKeychainItemFreeContent},
};
#pragma clang diagnostic pop

static NSWindow *mainWindow;
static NSString *port;

static void fail(NSString *what) {
    fflush(stdout);
    fprintf(stderr, "FAIL %s\n", what.UTF8String);
    _exit(1);
}
static void onMain(void (^work)(void)) { dispatch_sync(dispatch_get_main_queue(), work); }

// Waits on this thread while the app keeps running on its own.
static void until(NSString *what, BOOL (^met)(void)) {
    for (int i = 0; i < 400; i++) {
        __block BOOL yes;
        onMain(^{ yes = met(); });
        if (yes) return;
        usleep(25000);
    }
    fail([@"timed out: " stringByAppendingString:what]);
}
static void expect(NSString *what, BOOL yes) { if (!yes) fail(what); }

static id js(WKWebView *view, NSString *code) {
    dispatch_semaphore_t done = dispatch_semaphore_create(0);
    __block id value; __block NSError *error;
    onMain(^{ [view evaluateJavaScript:code completionHandler:^(id r, NSError *e) {
        value = r; error = e; dispatch_semaphore_signal(done); }]; });
    if (dispatch_semaphore_wait(done, dispatch_time(DISPATCH_TIME_NOW, 10 * NSEC_PER_SEC)))
        fail([@"no answer: " stringByAppendingString:code]);
    if (error && error.code != WKErrorJavaScriptResultTypeIsUnsupported)
        fail([NSString stringWithFormat:@"%@: %@", code, error]);
    return value;
}
static void check(WKWebView *view, NSString *code) {
    for (int i = 0; i < 400; i++) {
        if ([js(view, [NSString stringWithFormat:@"!!(%@)", code]) boolValue]) return;
        usleep(25000);
    }
    fail([@"timed out: " stringByAppendingString:code]);
}

static void collect(NSView *view, NSMutableArray *all) {
    if ([view isKindOfClass:WKWebView.class]) [all addObject:view];
    for (NSView *child in view.subviews) collect(child, all);
}
static WKWebView *find(NSWindow *window, BOOL (^fits)(WKWebView *)) {
    NSMutableArray *all = [NSMutableArray new];
    collect(window.contentView, all);
    for (WKWebView *view in all) if (fits(view)) return view;
    return nil;
}
static NSWindow *popupWindow(void) {
    for (NSWindow *window in NSApp.windows)
        if (window.visible && [NSStringFromClass([window.delegate class]) isEqual:@"FloePageHost"])
            return window;
    return nil;
}

static void press(WKWebView *view, double x, double y) {
    usleep(300000); // WebKit takes no input before the first paint.
    onMain(^{
        NSPoint at = [view convertPoint:NSMakePoint(x, view.flipped ? y : view.bounds.size.height - y) toView:nil];
        for (NSNumber *type in @[@(NSEventTypeLeftMouseDown), @(NSEventTypeLeftMouseUp)]) {
            NSEvent *event = [NSEvent mouseEventWithType:type.integerValue location:at modifierFlags:0
                timestamp:NSProcessInfo.processInfo.systemUptime windowNumber:view.window.windowNumber
                context:nil eventNumber:0 clickCount:1 pressure:1];
            if (type.integerValue == NSEventTypeLeftMouseDown) [view mouseDown:event];
            else [view mouseUp:event];
        }
    });
}

static void ignore(id self, SEL name, BOOL yes) {}
static NSUInteger seen(id self, SEL name) { return NSWindowOcclusionStateVisible; }

// Finds the window and its interface once floe is up, then runs `work` on this thread.
static void whenReady(void (^work)(WKWebView *chrome)) {
    // Stay out of the way of whoever uses this Mac, and run on a locked one.
    method_setImplementation(class_getInstanceMethod(NSApplication.class, @selector(activateIgnoringOtherApps:)), (IMP)ignore);
    method_setImplementation(class_getInstanceMethod(NSWindow.class, @selector(occlusionState)), (IMP)seen);
    dispatch_async(dispatch_get_global_queue(0, 0), ^{
        until(@"floe's window", ^BOOL {
            for (NSWindow *window in NSApp.windows)
                if ([window.title isEqual:@"floe"] && window.visible) mainWindow = window;
            return mainWindow != nil; });
        __block WKWebView *chrome;
        until(@"floe's interface", ^BOOL {
            chrome = find(mainWindow, ^BOOL(WKWebView *view) { return [view.title isEqual:@"floe"]; });
            return chrome != nil; });
        check(chrome, @"typeof state==='object' && !!state");
        work(chrome);
    });
}
