// Run with tools/macos-popups.sh. Loaded into a debug build of floe, it presses
// the buttons of tools/fixtures/site.html with real events, and the keys of the
// Edit menu in the fields of tools/fixtures/fields.html. Before that it splits
// the window, carries a pane by its dots and makes a folder.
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
static id dialog(id self, SEL name) { return NSAccessibilityDialogSubrole; }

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
    });
    until([NSString stringWithFormat:@"the popup is %@", NSStringFromSize(size)], ^BOOL {
        return NSEqualSizes(popup.bounds.size, size); }); // macOS may still be opening it
    expect(@"the popup has an opener", [js(popup, @"!!opener") boolValue]);
    return popup;
}
// The same sign-in in a tab beside the site.
static WKWebView *signInTab(WKWebView *chrome, WKWebView *site, double y, long tabs, long opener) {
    press(site, 20, y);
    check(chrome, [NSString stringWithFormat:@"state.tabs.length===%ld && state.active!==%ld && active().title==='Account' && !active().loading", tabs + 1, opener]);
    __block WKWebView *tab;
    until(@"the tab is on screen", ^BOOL {
        tab = find(mainWindow, ^BOOL(WKWebView *v) {
            return [v.title isEqual:@"Account"] && !v.hiddenOrHasHiddenAncestor && v.superview.alphaValue == 1; });
        return tab != nil; });
    onMain(^{
        expect(@"no window for a tab", popupWindow() == nil);
        expect(@"the tab uses the container's store", site.configuration.websiteDataStore == tab.configuration.websiteDataStore
            || [tab.configuration.websiteDataStore.identifier isEqual:site.configuration.websiteDataStore.identifier]);
        expect(@"the tab fills the pane", NSEqualSizes(tab.bounds.size, site.bounds.size));
    });
    expect(@"the tab has an opener", [js(tab, @"!!opener") boolValue]);
    return tab;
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

    // With a size, with an address that comes later and with "popup" alone it is a
    // window. Without any of these it is a tab, also when its address comes later.
    NSSize sizes[] = {{500, 600}, {500, 600}, {980, 760}};
    int rows[] = {25, 75, 225, 125, 275};
    for (int i = 0; i < 5; i++) {
        __weak WKWebView *left;
        @autoreleasepool {
            WKWebView *popup = i < 3 ? signIn(site, rows[i], sizes[i]) : signInTab(chrome, site, rows[i], tabs, opener);
            left = popup;
            press(popup, 50, 50);
            gone();
        }
        check(chrome, [NSString stringWithFormat:@"state.tabs.length===%ld && state.active===%ld", tabs, opener]);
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
        check(site, @"popup.closed && answers.length===5");
        expect(@"the tab stays", [js(chrome, @"state.tabs.length") longValue] == tabs);
    }
    // A page without an address is seen too.
    press(site, 20, 325);
    check(chrome, [NSString stringWithFormat:@"state.tabs.length===%ld && active().title==='Receipt' && !active().loading && !address.value", tabs + 1]);
    until(@"the written page is on screen", ^BOOL {
        return find(mainWindow, ^BOOL(WKWebView *v) {
            return [v.title isEqual:@"Receipt"] && !v.hiddenOrHasHiddenAncestor && v.superview.alphaValue == 1 && v.bounds.size.width > 300; }) && !popupWindow(); });
    // WebKit gives it the address of the site a moment later, which it must not keep.
    usleep(300000);
    check(chrome, @"active().url==='about:blank#page' && !address.value");
    js(chrome, [NSString stringWithFormat:@"send({close:state.active});send({select:%ld});0", opener]);
    check(chrome, [NSString stringWithFormat:@"state.tabs.length===%ld && state.active===%ld", tabs, opener]);
    // A plain link gets a tab.
    press(site, 20, 175);
    check(chrome, [NSString stringWithFormat:@"state.tabs.length===%ld && active().url.endsWith('/fixture-link') && !active().loading", tabs + 1]);
    js(chrome, [NSString stringWithFormat:@"send({close:state.active});send({select:%ld});0", opener]);
    check(chrome, [NSString stringWithFormat:@"state.tabs.length===%ld && state.active===%ld", tabs, opener]);
    // A popup goes with its tab.
    @autoreleasepool { signIn(site, 25, sizes[0]); }
    js(chrome, [NSString stringWithFormat:@"send({close:%ld});0", opener]);
    gone();
    printf("PASS popups in %s: opener, message, close, tab, written page, store, user agent, link and ownership\n", place.UTF8String);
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
static void editing(WKWebView *chrome) {
    onMain(^{
        board = [NSPasteboard pasteboardWithUniqueName];
        for (NSString *name in @[@"keyWindow", @"mainWindow"])
            method_setImplementation(class_getInstanceMethod(NSApplication.class, NSSelectorFromString(name)), (IMP)inFront);
        method_setImplementation(class_getInstanceMethod(NSApplication.class, @selector(isActive)), (IMP)always);
        method_setImplementation(class_getInstanceMethod(NSWindow.class, @selector(isKeyWindow)), (IMP)isFront);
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
        // Google's needs no size to be a window.
        NSString *features = [host hasPrefix:@"accounts"] ? @"''" : @"size";
        js(site, [NSString stringWithFormat:@"sized.onclick=()=>popup=open('%@','live',%@);0", pages[host], features]);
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

/* ---------- panes and folders ---------- */
static void mouse(WKWebView *view, NSEventType type, double x, double y) {
    onMain(^{
        NSPoint at = [view convertPoint:NSMakePoint(x, view.flipped ? y : view.bounds.size.height - y) toView:nil];
        NSEvent *event = [NSEvent mouseEventWithType:type location:at modifierFlags:0
            timestamp:NSProcessInfo.processInfo.systemUptime windowNumber:view.window.windowNumber
            context:nil eventNumber:0 clickCount:1 pressure:type == NSEventTypeLeftMouseUp ? 0 : 1];
        if (type == NSEventTypeLeftMouseDown) [view mouseDown:event];
        else if (type == NSEventTypeLeftMouseDragged) [view mouseDragged:event];
        else [view mouseUp:event];
    });
    usleep(12000);
}
static NSPoint middle(WKWebView *view, NSString *node) {
    NSArray *at = js(view, [NSString stringWithFormat:
        @"(()=>{const r=(%@).getBoundingClientRect();return [r.x+r.width/2,r.y+r.height/2]})()", node]);
    return NSMakePoint([at[0] doubleValue], [at[1] doubleValue]);
}
static WKWebView *shown(NSString *title) {
    return find(mainWindow, ^BOOL(WKWebView *v) { return [v.title isEqual:title] && !v.hiddenOrHasHiddenAncestor; });
}
static NSString *const REST = @"floeCurve.resting && !tileDrag && !tiling && !arranged && views.every(v=>!v.leaving)";
static NSString *path(NSString *name) { return [NSString stringWithFormat:@"send({go:'http://127.0.0.1:%@/%@'});0", port, name]; }

static void panes(WKWebView *chrome) {
    // Every step the native view takes from its skeleton to the page.
    NSMutableArray<NSNumber *> *alphas = [NSMutableArray new];
    js(chrome, @"send('new');0");
    check(chrome, [@"active().url==='about:blank' && " stringByAppendingString:REST]);
    js(chrome, path(@"site"));
    for (int i = 0; i < 900; i++) {
        onMain(^{
            WKWebView *page = shown(@"Site");
            if (page) [alphas addObject:@(page.superview.layer.presentationLayer ? page.superview.layer.presentationLayer.opacity : page.superview.alphaValue)];
        });
        if (alphas.lastObject.doubleValue >= 1 && alphas.count > 40) break;
        usleep(4000);
    }
    double last = 0; int between = 0;
    for (NSNumber *a in alphas) {
        if (a.doubleValue < last - .001) fail([NSString stringWithFormat:@"the page flickers: %@", alphas]);
        between += a.doubleValue > .02 && a.doubleValue < .98;
        last = a.doubleValue;
    }
    if (last < 1 || between < 3) fail([NSString stringWithFormat:@"no fade: %@", alphas]);
    check(chrome, @"!active().fresh && !document.querySelector('.skel')");
    printf("PASS a page fades in over its skeleton in %d steps and never back\n", between);

    long a = [js(chrome, @"state.active") longValue];
    js(chrome, @"send('new');0");
    check(chrome, @"active().url==='about:blank'");
    js(chrome, path(@"fields"));
    check(chrome, @"active().title==='Fields' && !active().fresh");
    long b = [js(chrome, @"state.active") longValue];
    js(chrome, [NSString stringWithFormat:@"send({select:%ld});send({dropTab:%ld});0", a, b]);
    check(chrome, [@"state.panes.length===2 && " stringByAppendingString:REST]);
    __block NSRect left, right;
    void (^measure)(void) = ^{ onMain(^{
        WKWebView *one = shown(@"Site"), *two = shown(@"Fields");
        left = [one.superview convertRect:one.superview.bounds toView:nil];
        right = [two.superview convertRect:two.superview.bounds toView:nil];
    }); };
    until(@"both pages", ^BOOL { return shown(@"Site") && shown(@"Fields"); });
    measure();
    expect(@"side by side", NSMaxX(left) <= NSMinX(right) && fabs(NSMinY(left) - NSMinY(right)) < 1);

    // Carried down by its dots, the first page goes under the other.
    NSString *knob = [NSString stringWithFormat:@"views.find(v=>v.id===%ld).knob", a];
    NSPoint from = middle(chrome, knob);
    NSArray *area = js(chrome, @"[main.x,main.y,main.w,main.h]");
    double x = [area[0] doubleValue] + [area[2] doubleValue] / 2, y = [area[1] doubleValue] + [area[3] doubleValue] * .85;
    mouse(chrome, NSEventTypeLeftMouseDown, from.x, from.y);
    for (int i = 1; i <= 14; i++) mouse(chrome, NSEventTypeLeftMouseDragged, from.x + (x - from.x) * i / 14, from.y + (y - from.y) * i / 14);
    check(chrome, [NSString stringWithFormat:@"tiling?.shape==='top' && tiling.panes[1]===%ld", a]);
    expect(@"nothing is marked", [js(chrome, @"String(getSelection())") length] == 0);
    mouse(chrome, NSEventTypeLeftMouseUp, x, y);
    check(chrome, [@"state.shape==='top' && " stringByAppendingString:REST]);
    usleep(400000);
    measure();
    expect(@"one above the other", NSMinY(right) >= NSMaxY(left) && fabs(NSWidth(left) - NSWidth(right)) < 1);

    // A click opens the menu over the pages.
    js(chrome, @"send('warm');0");
    from = middle(chrome, knob);
    press(chrome, from.x, from.y);
    __block WKWebView *over;
    until(@"the menu of a pane", ^BOOL {
        over = find(mainWindow, ^BOOL(WKWebView *v) { return v != chrome && [v.title isEqual:@"floe"] && !v.hiddenOrHasHiddenAncestor; });
        return over != nil; });
    check(over, @"menus.on && menus.p.value===1");
    NSString *words = js(over, @"[...document.querySelectorAll('.pick .o span')].map(n=>n.textContent).join()");
    expect(words, [words isEqual:@"Swap panes,Switch to horizontal,Unsplit,Close pane"]);
    js(over, @"document.querySelectorAll('.pick .o')[1].click();0");
    check(chrome, [@"state.shape==='left' && state.panes.length===2 && " stringByAppendingString:REST]);

    // A new tab stands alone, and the split is still there.
    js(chrome, @"send('new');0");
    check(chrome, [@"state.panes.length===1 && state.splits.length===1 && " stringByAppendingString:REST]);
    js(chrome, [NSString stringWithFormat:@"send({close:state.active});send({select:%ld});0", b]);
    check(chrome, [@"state.panes.length===2 && " stringByAppendingString:REST]);
    js(chrome, [NSString stringWithFormat:@"send({close:%ld});0", a]);
    check(chrome, [@"state.panes.length===1 && !state.splits.length && " stringByAppendingString:REST]);
    printf("PASS panes are carried by their dots, turned from their menu, and a split ends with its tabs\n");

    js(chrome, @"$('scroll').dispatchEvent(new MouseEvent('contextmenu',{bubbles:true,cancelable:true,clientX:90,clientY:500}));0");
    check(chrome, @"menus.on && menus.p.value===1");
    js(chrome, @"[...document.querySelectorAll('.pick .o')].find(n=>n.textContent==='Pin Folder').click();0");
    check(chrome, @"!!naming && document.activeElement.matches('.rename')");
    js(chrome, @"document.activeElement.value='Reading';naming.end(true);0");
    check(chrome, @"state.folders.length===1 && state.folders[0].pinned && state.folders[0].name==='Reading'");
    js(chrome, [NSString stringWithFormat:@"send({shelve:[%ld,state.folders[0].id]});0", b]);
    check(chrome, [NSString stringWithFormat:@"state.tabs.find(t=>t.id===%ld).pinned && %@", b, REST]);
    js(chrome, @"heads.values().next().value.fold.click();0");
    check(chrome, [NSString stringWithFormat:@"!state.folders[0].open && getComputedStyle(cells.get(%ld).n).visibility==='hidden' && %@", b, REST]);
    // Its tab stays when the folder goes, and keeps its pin.
    js(chrome, @"send({deleteFolder:state.folders[0].id});0");
    check(chrome, [NSString stringWithFormat:@"!state.folders.length && state.tabs.find(t=>t.id===%ld).pinned", b]);
    js(chrome, [NSString stringWithFormat:@"send({pin:%ld});send({close:%ld});0", b, b]);
    check(chrome, [NSString stringWithFormat:@"!state.tabs.some(t=>t.id===%ld)", b]);
    printf("PASS a pinned folder is made from the menu, named, filled and folded\n");
}

__attribute__((constructor)) static void begin(void) {
    if (!(port = NSProcessInfo.processInfo.environment[@"FLOE_PORT"])) return;
    // Stay out of the way of whoever uses this Mac, and run on a locked one.
    method_setImplementation(class_getInstanceMethod(NSApplication.class, @selector(activateIgnoringOtherApps:)), (IMP)ignore);
    method_setImplementation(class_getInstanceMethod(NSWindow.class, @selector(occlusionState)), (IMP)seen);
    // A window manager that tiles the screen leaves dialogs the size they are.
    method_setImplementation(class_getInstanceMethod(NSWindow.class, @selector(accessibilitySubrole)), (IMP)dialog);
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
        panes(chrome);
        lifecycle(chrome, @"school", @"Personal");
        js(chrome, @"send({addWorkspace:['work',null]});0");
        check(chrome, @"state.spaces.at(-1)[1]==='work' && state.current===state.spaces.at(-1)[0]");
        lifecycle(chrome, @"work", @"a container");
        editing(chrome);
        if ([NSProcessInfo.processInfo.environment[@"FLOE_LIVE"] isEqual:@"live"]) live(chrome);
        js(chrome, @"send({deleteContainer:state.current});0");
        check(chrome, @"state.spaces.length===1");
        sleep(1);
        fflush(stdout);
        _exit(0);
    });
}
