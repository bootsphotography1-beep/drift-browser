// Run with tools/macos-popups.sh. Loaded into a debug build of floe, it presses
// the buttons of tools/fixtures/site.html with real events, and the keys of the
// Edit menu in the fields of tools/fixtures/fields.html. It also points at the
// pictures of tools/fixtures/pictures.html.
#import <AppKit/AppKit.h>
#import <WebKit/WebKit.h>
#import <dlfcn.h>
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

// The app never becomes active, so the window with the keyboard is named here.
// Copies go to a pasteboard of this run and not to the one of whoever uses the Mac.
static NSWindow *front;
static NSPasteboard *board;
static id inFront(id self, SEL name) { return front; }
static BOOL always(id self, SEL name) { return YES; }
static BOOL isFront(id self, SEL name) { return self == front; }
static void keyboard(NSWindow *window) {
    if (front == window) return;
    NSWindow *before = front;
    front = window;
    [before resignKeyWindow];
    [window becomeKeyWindow];
}
static id general(id self, SEL name) { return board; }
static id (*anyBoard)(id, SEL, NSString *);
static id named(id self, SEL name, NSString *which) {
    return [which isEqual:NSPasteboardNameGeneral] ? board : anyBoard(self, name, which);
}
static void command(WKWebView *view, NSString *key, BOOL shift) {
    int code = [@{@"a": @0, @"c": @8, @"v": @9, @"x": @7, @"z": @6}[key] intValue];
    onMain(^{
        [NSApp postEvent:[NSEvent keyEventWithType:NSEventTypeKeyDown location:NSZeroPoint
            modifierFlags:NSEventModifierFlagCommand | (shift ? NSEventModifierFlagShift : 0)
            timestamp:NSProcessInfo.processInfo.systemUptime windowNumber:view.window.windowNumber context:nil
            characters:key charactersIgnoringModifiers:shift ? key.uppercaseString : key
            isARepeat:NO keyCode:code] atStart:NO];
    });
    usleep(150000);
}
static void focus(WKWebView *view, NSString *field) {
    onMain(^{ keyboard(view.window); [view.window makeFirstResponder:view]; });
    js(view, [NSString stringWithFormat:@"%@.focus();0", field]);
}
static void copied(NSString *text) {
    until([@"copied " stringByAppendingString:text], ^BOOL {
        return [[board stringForType:NSPasteboardTypeString] isEqual:text]; });
}
static void clear(void) { onMain(^{ [board clearContents]; }); }

// Undo, redo, cut, copy, paste and select all in one field of a view.
static void edits(WKWebView *view, NSString *field, NSString *text) {
    NSString *(^is)(NSString *) = ^(NSString *value) {
        return [NSString stringWithFormat:@"%@.value==='%@'", field, value]; };
    js(view, [NSString stringWithFormat:@"%@.value='%@';0", field, text]);
    focus(view, field);
    clear();
    command(view, @"a", NO); command(view, @"c", NO);
    copied(text);
    check(view, is(text));
    clear();
    command(view, @"x", NO);
    copied(text);
    check(view, is(@""));
    command(view, @"z", NO); check(view, is(text));
    command(view, @"z", YES); check(view, is(@""));
    command(view, @"v", NO); check(view, is(text));
}
static void fields(WKWebView *view, NSString *place) {
    edits(view, @"plain", @"ice floe");
    NSArray *keys = js(view, @"keys");
    expect([NSString stringWithFormat:@"the page sees every key once: %@", keys],
        [keys isEqual:@[@"a", @"c", @"x", @"z", @"shift z", @"v"]]);
    // A password can be pasted and replaced, and never copied.
    focus(view, @"secret");
    command(view, @"v", NO); check(view, @"secret.value==='ice floe'");
    clear();
    command(view, @"a", NO); command(view, @"c", NO); command(view, @"x", NO);
    expect(@"a password stays", [js(view, @"secret.value") isEqual:@"ice floe"]
        && ![board stringForType:NSPasteboardTypeString]);
    onMain(^{ [board setString:@"new" forType:NSPasteboardTypeString]; });
    command(view, @"v", NO); check(view, @"secret.value==='new'");
    // A page that handles a key itself keeps it.
    focus(view, @"own");
    command(view, @"v", NO); check(view, @"own.value==='new'");
    command(view, @"z", NO); check(view, @"undone===1");
    expect(@"the menu leaves a handled key alone", [js(view, @"own.value") isEqual:@"new"]);
    // This build may not use passkeys, so no page hears that it can.
    check(view, @"passkey==='NotSupportedError' && !('PublicKeyCredential' in window)");
    printf("PASS edit keys and no passkeys in %s\n", place.UTF8String);
}
static void pose(void) {
    onMain(^{
        for (NSString *name in @[@"keyWindow", @"mainWindow"])
            method_setImplementation(class_getInstanceMethod(NSApplication.class, NSSelectorFromString(name)), (IMP)inFront);
        method_setImplementation(class_getInstanceMethod(NSApplication.class, @selector(isActive)), (IMP)always);
        method_setImplementation(class_getInstanceMethod(NSWindow.class, @selector(isKeyWindow)), (IMP)isFront);
    });
}
static void editing(WKWebView *chrome) {
    onMain(^{
        board = [NSPasteboard pasteboardWithUniqueName];
        Class boards = object_getClass(NSPasteboard.class);
        method_setImplementation(class_getInstanceMethod(boards, @selector(generalPasteboard)), (IMP)general);
        anyBoard = (void *)method_setImplementation(
            class_getInstanceMethod(boards, @selector(pasteboardWithName:)), (IMP)named);
        // AppKit adds dictation, emoji and more after these.
        NSMutableArray *titles = [NSMutableArray new];
        for (NSMenuItem *item in [NSApp.mainMenu itemWithTitle:@"Edit"].submenu.itemArray
                ?: NSApp.mainMenu.itemArray.lastObject.submenu.itemArray) [titles addObject:item.title];
        expect([NSString stringWithFormat:@"the Edit menu: %@", titles],
            [[titles subarrayWithRange:NSMakeRange(0, MIN(8, titles.count))] isEqual:@[@"Undo", @"Redo", @"", @"Cut", @"Copy", @"Paste", @"Delete", @"Select All"]]);
    });
    js(chrome, [NSString stringWithFormat:@"send({go:'http://127.0.0.1:%@/fields'});0", port]);
    check(chrome, @"active().title==='Fields' && !active().loading");
    __block WKWebView *page;
    until(@"the fields", ^BOOL { page = find(mainWindow, ^BOOL(WKWebView *v) {
        return [v.title isEqual:@"Fields"] && !v.hiddenOrHasHiddenAncestor; }); return page != nil; });
    fields(page, @"a page");
    // While a divider or a tab is dragged, nothing in a page can be marked.
    NSString *mark = @"getSelection().selectAllChildren(words), String(getSelection())";
    js(chrome, @"hold(true);0");
    check(page, @"getComputedStyle(words).webkitUserSelect==='none'");
    js(chrome, @"hold(false);0");
    check(page, @"getComputedStyle(words).webkitUserSelect!=='none'");
    expect(@"text can be marked again", [js(page, mark) length] > 0);

    js(chrome, [NSString stringWithFormat:@"send({go:'http://127.0.0.1:%@/site'});0", port]);
    check(chrome, @"active().title==='Site' && !active().loading");
    until(@"the site", ^BOOL { page = find(mainWindow, ^BOOL(WKWebView *v) {
        return [v.title isEqual:@"Site"] && !v.hiddenOrHasHiddenAncestor; }); return page != nil; });
    js(page, @"sized.onclick=()=>popup=open('/fields','fields',size);0");
    press(page, 20, 25);
    __block WKWebView *popup;
    until(@"the fields in a popup", ^BOOL {
        popup = popupWindow() ? find(popupWindow(), ^BOOL(WKWebView *v) { return [v.title isEqual:@"Fields"]; }) : nil;
        return popup != nil; });
    fields(popup, @"a popup");
    onMain(^{ [popupWindow() performClose:nil]; });
    gone();
    js(chrome, @"send('new');0");
    check(chrome, @"!!document.querySelector('.start input')");
    edits(chrome, @"document.querySelector('.start input')", @"ice floe");
    printf("PASS edit keys in floe's own field\n");
}

// Live Text: WebKit has VisionKit read a picture under the pointer and lays
// text that can be marked over it.
static int readings;
static int (*anyReading)(id, SEL, id, id, id);
static int reading(id self, SEL name, id request, id progress, id done) {
    readings++;
    return anyReading(self, name, request, progress, done);
}
static CGFloat moved(id self, SEL name) { return 3; }
static void mouse(WKWebView *view, NSEventType type, double x, double y, int clicks) {
    NSEvent *event = [NSEvent mouseEventWithType:type
        location:[view convertPoint:NSMakePoint(x, view.flipped ? y : view.bounds.size.height - y) toView:nil]
        modifierFlags:0 timestamp:NSProcessInfo.processInfo.systemUptime
        windowNumber:view.window.windowNumber context:nil eventNumber:0 clickCount:clicks
        pressure:type == NSEventTypeLeftMouseDown];
    if (type == NSEventTypeLeftMouseDown) [view mouseDown:event];
    else if (type == NSEventTypeLeftMouseUp) [view mouseUp:event];
    else for (NSTrackingArea *area in view.trackingAreas)
        if (area.options & NSTrackingMouseMoved && [area.owner respondsToSelector:@selector(mouseMoved:)])
            [(id)area.owner mouseMoved:event];
}
static void point(WKWebView *view, double x, double y) {
    onMain(^{ mouse(view, NSEventTypeMouseMoved, x, y, 0); });
    usleep(100000);
}
// What a double click marks.
static NSString *marked(WKWebView *view, double x, double y) {
    js(view, @"getSelection().empty();0");
    for (int clicks = 1; clicks < 3; clicks++) {
        onMain(^{
            mouse(view, NSEventTypeLeftMouseDown, x, y, clicks);
            mouse(view, NSEventTypeLeftMouseUp, x, y, clicks);
        });
        usleep(100000);
    }
    usleep(400000);
    return js(view, @"String(getSelection()).trim()");
}
static void pictures(WKWebView *chrome) {
    onMain(^{
        dlopen("/System/Library/PrivateFrameworks/VisionKitCore.framework/VisionKitCore", RTLD_NOW);
        Method read = class_getInstanceMethod(NSClassFromString(@"VKCImageAnalyzer"),
            NSSelectorFromString(@"processRequest:progressHandler:completionHandler:"));
        expect(@"this Mac has Live Text", read != NULL);
        anyReading = (void *)method_setImplementation(read, (IMP)reading);
        // WebKit reads no picture after a move that covers no distance.
        for (NSString *name in @[@"deltaX", @"deltaY"])
            method_setImplementation(class_getInstanceMethod(NSEvent.class, NSSelectorFromString(name)), (IMP)moved);
    });
    js(chrome, [NSString stringWithFormat:@"send({go:'http://127.0.0.1:%@/pictures'});0", port]);
    check(chrome, @"active().title==='Pictures' && !active().loading");
    __block WKWebView *page;
    until(@"the pictures", ^BOOL { page = find(mainWindow, ^BOOL(WKWebView *v) {
        return [v.title isEqual:@"Pictures"] && !v.hiddenOrHasHiddenAncestor; }); return page != nil; });
    onMain(^{ keyboard(page.window); [page.window makeFirstResponder:page]; });
    usleep(500000);
    NSMutableArray *found = [NSMutableArray new];
    for (int i = 0; i < 2; i++) {
        double y = 90 + 180 * i;
        onMain(^{ readings = 0; });
        point(page, 80, 395); // Come from the text below.
        for (int j = 0; j < 4; j++) point(page, 180 + 3 * j, y);
        until(@"WebKit looks at the picture", ^BOOL { return readings > 0; });
        sleep(3);
        [found addObject:marked(page, 180, y)];
    }
    NSString *words = marked(page, 80, 395);
    printf("marked in pictures: \"%s\", \"%s\"; in a paragraph: \"%s\"\n",
        [found[0] UTF8String], [found[1] UTF8String], words.UTF8String);
    expect(@"text of the page can be marked", [words isEqual:@"Paragraph"]);
    expect(@"text inside a picture cannot be marked", [found isEqual:@[@"", @""]]);
    printf("PASS no Live Text over pictures\n");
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
        NSString *mode = NSProcessInfo.processInfo.environment[@"FLOE_LIVE"];
        if ([mode isEqual:@"pictures"]) { pose(); pictures(chrome); fflush(stdout); _exit(0); }
        lifecycle(chrome, @"school", @"Personal");
        js(chrome, @"send({addWorkspace:['work',null]});0");
        check(chrome, @"state.spaces.at(-1)[1]==='work' && state.current===state.spaces.at(-1)[0]");
        lifecycle(chrome, @"work", @"a container");
        pose();
        editing(chrome);
        pictures(chrome);
        if ([mode isEqual:@"live"]) live(chrome);
        js(chrome, @"send({deleteContainer:state.current});0");
        check(chrome, @"state.spaces.length===1");
        sleep(1);
        fflush(stdout);
        _exit(0);
    });
}
