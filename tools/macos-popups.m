// Run with tools/macos-popups.sh. Loaded into a debug build of floe, it presses
// the buttons of tools/fixtures/site.html with real events.
#import <AppKit/AppKit.h>
#import <WebKit/WebKit.h>
#import <objc/runtime.h>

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

static WKWebView *signIn(WKWebView *site, double y, NSSize size) {
    press(site, 20, y);
    until(@"a popup opens", ^BOOL { return popupWindow() != nil; });
    __block WKWebView *popup;
    onMain(^{ popup = find(popupWindow(), ^BOOL(WKWebView *view) { return YES; }); });
    until(@"the popup names its site", ^BOOL {
        return [popupWindow().title isEqual:@"http://localhost · Account"]; });
    onMain(^{
        NSUUID *store = popup.configuration.websiteDataStore.identifier;
        expect(@"the popup uses the container's store", site.configuration.websiteDataStore == popup.configuration.websiteDataStore
            || [store isEqual:site.configuration.websiteDataStore.identifier]);
        expect(@"the popup has the desktop user agent", [popup.customUserAgent isEqual:site.customUserAgent]
            && [popup.customUserAgent containsString:@"Safari/"]);
        expect(@"the popup is attached to the window", popupWindow().parentWindow == mainWindow);
        NSSize actual = popup.bounds.size;
        if (!NSEqualSizes(actual, size)) fail([NSString stringWithFormat:@"popup is %@", NSStringFromSize(actual)]);
    });
    expect(@"the popup has an opener", [js(popup, @"!!opener") boolValue]);
    return popup;
}
static void gone(void) { until(@"the popup is gone", ^BOOL { return popupWindow() == nil; }); }

static void lifecycle(WKWebView *chrome, NSString *user, NSString *place) {
    js(chrome, [NSString stringWithFormat:@"send({go:'http://localhost:%@/login/%@'});0", port, user]);
    check(chrome, @"active().title==='Plain' && !active().loading");
    js(chrome, [NSString stringWithFormat:@"send({go:'http://127.0.0.1:%@/site'});0", port]);
    check(chrome, @"active().title==='Site' && !active().loading");
    __block WKWebView *site;
    until(@"the site is on screen", ^BOOL {
        site = find(mainWindow, ^BOOL(WKWebView *v) {
            return [v.title isEqual:@"Site"] && !v.hiddenOrHasHiddenAncestor; });
        return site != nil; });
    long opener = [js(chrome, @"state.active") longValue], tabs = [js(chrome, @"state.tabs.length") longValue];
    usleep(200000);
    expect(@"no window without a click", [js(site, @"uninvited") isEqual:@"null"]);
    onMain(^{ expect(@"no popup yet", popupWindow() == nil); });

    NSSize sizes[] = {{500, 600}, {500, 600}, {980, 760}};
    for (int i = 0; i < 3; i++) {
        __weak WKWebView *left;
        @autoreleasepool {
            WKWebView *popup = signIn(site, 25 + 50 * i, sizes[i]);
            left = popup;
            press(popup, 50, 50);
            gone();
        }
        check(site, [NSString stringWithFormat:@"answers.length===%d && popup.closed", i + 1]);
        NSDictionary *got = js(site, @"answers.at(-1)");
        expect([NSString stringWithFormat:@"answer %@", got],
            [got[@"cookie"] isEqual:[@"user=" stringByAppendingString:user]] && [got[@"from"] boolValue]
            && [got[@"origin"] isEqual:[@"http://localhost:" stringByAppendingString:port]]
            && [got[@"agent"] isEqual:js(site, @"navigator.userAgent")]);
        until(@"the closed view is released", ^BOOL { return left == nil; });
    }
    // The close button, then Command + W, which must leave the tab alone.
    // WebKit reports a window as closed once nothing holds its view.
    for (int i = 0; i < 2; i++) {
        @autoreleasepool { signIn(site, 25, sizes[0]); }
        onMain(^{
            NSWindow *window = popupWindow();
            if (!i) { [window performClose:nil]; return; }
            [NSApp postEvent:[NSEvent keyEventWithType:NSEventTypeKeyDown location:NSZeroPoint
                modifierFlags:NSEventModifierFlagCommand timestamp:NSProcessInfo.processInfo.systemUptime
                windowNumber:window.windowNumber context:nil characters:@"w"
                charactersIgnoringModifiers:@"w" isARepeat:NO keyCode:13] atStart:NO];
        });
        gone();
        check(site, @"popup.closed && answers.length===3");
        expect(@"the tab stays", [js(chrome, @"state.tabs.length") longValue] == tabs);
    }
    // A plain link gets a tab.
    press(site, 20, 175);
    check(chrome, [NSString stringWithFormat:@"state.tabs.length===%ld && active().url.endsWith('/fixture-link') && !active().loading", tabs + 1]);
    js(chrome, [NSString stringWithFormat:@"send({close:state.active});send({select:%ld});0", opener]);
    check(chrome, [NSString stringWithFormat:@"state.tabs.length===%ld && state.active===%ld", tabs, opener]);
    // A popup goes with its tab.
    @autoreleasepool { signIn(site, 25, sizes[0]); }
    js(chrome, [NSString stringWithFormat:@"send({close:%ld});0", opener]);
    gone();
    printf("PASS popups in %s: opener, message, close, store, user agent, link and ownership\n", place.UTF8String);
}

static void live(WKWebView *chrome) {
    js(chrome, [NSString stringWithFormat:@"send({go:'http://127.0.0.1:%@/site'});0", port]);
    check(chrome, @"active().title==='Site' && !active().loading");
    __block WKWebView *site;
    until(@"the site", ^BOOL { site = find(mainWindow, ^BOOL(WKWebView *v) {
        return [v.title isEqual:@"Site"] && !v.hiddenOrHasHiddenAncestor; }); return site != nil; });
    // The public client of Google's OAuth Playground, and Apple's own sign-in page.
    NSDictionary *pages = @{
        @"accounts.google.com": @"https://accounts.google.com/o/oauth2/v2/auth?client_id=407408718192.apps.googleusercontent.com&redirect_uri=https%3A%2F%2Fdevelopers.google.com%2Foauthplayground&response_type=code&scope=openid",
        @"apple.com": @"https://appleid.apple.com/sign-in",
    };
    for (NSString *host in pages) {
        js(site, [NSString stringWithFormat:@"sized.onclick=()=>popup=open('%@','live',size);0", pages[host]]);
        press(site, 20, 25);
        until(@"the live popup", ^BOOL { return popupWindow() != nil; });
        __block WKWebView *popup;
        onMain(^{ popup = find(popupWindow(), ^BOOL(WKWebView *v) { return YES; }); });
        sleep(6);
        NSString *text = js(popup, @"document.title+' | '+location.host+' | '+document.body.innerText.slice(0,160).replace(/\\s+/g,' ')");
        __block NSString *title;
        onMain(^{ title = popupWindow().title; });
        printf("LIVE %s: window \"%s\" page \"%s\"\n", host.UTF8String, title.UTF8String, text.UTF8String);
        expect(@"the provider accepts the browser", ![text containsString:@"disallowed_useragent"]
            && ![text containsString:@"may not be secure"] && [title containsString:host]);
        onMain(^{ [popupWindow() performClose:nil]; });
        gone();
    }
}

__attribute__((constructor)) static void begin(void) {
    if (!(port = NSProcessInfo.processInfo.environment[@"FLOE_PORT"])) return;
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
        lifecycle(chrome, @"school", @"Personal");
        js(chrome, @"send({addWorkspace:['work',null]});0");
        check(chrome, @"state.spaces.at(-1)[1]==='work' && state.current===state.spaces.at(-1)[0]");
        lifecycle(chrome, @"work", @"a container");
        if ([NSProcessInfo.processInfo.environment[@"FLOE_LIVE"] isEqual:@"live"]) live(chrome);
        js(chrome, @"send({deleteContainer:state.current});0");
        check(chrome, @"state.spaces.length===1");
        sleep(1);
        fflush(stdout);
        _exit(0);
    });
}
