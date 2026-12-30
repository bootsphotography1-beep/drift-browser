// Run with tools/macos-popups.sh. Loaded into a debug build of floe, it presses
// the buttons of tools/fixtures/site.html with real events, and the keys of the
// Edit menu in the fields of tools/fixtures/fields.html. Before that it splits
// the window, carries a pane by its dots and makes a folder. It also points at
// the pictures of tools/fixtures/pictures.html.
#import <dlfcn.h>
#import "macos-probe.h"

static id dialog(id self, SEL name) { return NSAccessibilityDialogSubrole; }
static BOOL covered;
static NSUInteger maybeCovered(id self, SEL name) { return covered ? 0 : NSWindowOcclusionStateVisible; }
static void cover(BOOL yes) {
    onMain(^{ covered = yes;
        [NSNotificationCenter.defaultCenter postNotificationName:NSWindowDidChangeOcclusionStateNotification object:mainWindow]; });
    usleep(400000);
}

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

// A callback may still be the current URL when the tab is closed. Only the
// first visit should use the code. Subsequent visits use the same store.
static void revisit(WKWebView *chrome, NSString *user) {
    js(chrome, [NSString stringWithFormat:@"send({go:'http://localhost:%@/callback?code=once'});0", port]);
    check(chrome, @"active().title==='Plain' && active().url.endsWith('?code=once') && !active().loading");
    __block WKWebView *page;
    void (^account)(void) = ^{
        until(@"account page", ^BOOL {
            page = find(mainWindow, ^BOOL(WKWebView *v) {
                return [v.URL.host isEqual:@"localhost"] && !v.hiddenOrHasHiddenAncestor && !v.loading;
            });
            return page != nil;
        });
        check(page, [NSString stringWithFormat:@"document.cookie==='user=%@'", user]);
    };
    account();
    js(page, @"localStorage.login = 'saved'; sessionStorage.pending = 'yes'; 0");
    js(chrome, [NSString stringWithFormat:@"send({go:'http://127.0.0.1:%@/other'});0", port]);
    // Go sets the address before WebKit commits. Wait for the native view
    // before asking it to traverse its history.
    until(@"the other origin commits", ^BOOL {
        return [page.URL.path isEqual:@"/other"] && !page.loading;
    });
    js(chrome, @"send('back');0");
    check(chrome, @"active().url.endsWith('?code=once') && !active().loading");
    check(page, @"sessionStorage.pending==='yes'");
    js(chrome, @"send('forward');0");
    check(chrome, @"active().url.endsWith('/other') && !active().loading");
    js(chrome, @"send('back');0");
    check(chrome, @"active().url.endsWith('?code=once') && !active().loading");
    js(chrome, @"window.testPin=state.active;send({pin:testPin});0");
    check(chrome, @"active().pinned");
    js(chrome, @"send({close:testPin});0");
    check(chrome, @"state.tabs.some(t=>t.id===testPin && t.asleep && t.url.endsWith('/'))");
    page = nil;
    js(chrome, @"send({select:testPin});0");
    check(chrome, @"state.active===testPin && !active().loading");
    account();
    check(page, @"location.pathname==='/' && !location.search && localStorage.login==='saved'");
    js(chrome, @"send({pin:testPin});0");
    check(chrome, @"!active().pinned");
    js(chrome, @"send({close:testPin});0");
    check(chrome, @"state.canRestore");
    page = nil;
    js(chrome, @"send('restore');0");
    check(chrome, @"active().url.startsWith('http://localhost:') && !active().loading");
    account();
    check(page, @"localStorage.login==='saved'");
    printf("PASS history, pin unload, wake and reopen with cookie and localStorage (%s)\n", user.UTF8String);
}

static void lifecycle(WKWebView *chrome, NSString *user, NSString *place) {
    js(chrome, [NSString stringWithFormat:@"send({go:'http://localhost:%@/login/%@'});0", port, user]);
    check(chrome, @"active().title==='Plain' && !active().loading");
    revisit(chrome, user);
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
    __block WKWebView *linkTab;
    until(@"the linked document", ^BOOL {
        linkTab = find(mainWindow, ^BOOL(WKWebView *v) {
            return [v.URL.path isEqual:@"/fixture-link"] && !v.loading;
        });
        return linkTab != nil;
    });
    check(linkTab, @"!opener && document.referrer.endsWith('/site')");
    linkTab = nil;
    js(chrome, [NSString stringWithFormat:@"send({close:state.active});send({select:%ld});0", opener]);
    check(chrome, [NSString stringWithFormat:@"state.tabs.length===%ld && state.active===%ld", tabs, opener]);
    // A sign-in link can explicitly request an opener.
    js(site, @"link.rel='opener';link.href=idp;0");
    WKWebView *linked = signInTab(chrome, site, 175, tabs, opener);
    check(linked, @"document.referrer==='http://127.0.0.1:'+location.port+'/'");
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
    // WebKit can deny the entire context before checking the individual RP.
    check(view, @"nativeKeys && rejected.length===2 && rejected.every(e=>['SecurityError','NotAllowedError'].includes(e))");
    printf("PASS edit keys, native WebAuthn and refused unrelated RP in %s\n", place.UTF8String);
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
    check(chrome, @"passkeyUI.hint('https://auth.openai.com/') && passkeyUI.hint('https://example.org/passkey') && !passkeyUI.hint('https://example.org/?next=login') && !passkeyUI.hint('http://auth.openai.com/') && commandRows('passkey').some(row=>row[1].passkeys)===/^https?:/.test(active().url)");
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

/* ---------- the offer of Safari ---------- */
static WKWebView *shown(NSString *title);
static NSView *ofClass(NSView *view, NSString *name, BOOL (^fits)(NSView *)) {
    if ([NSStringFromClass(view.class) isEqual:name] && fits(view)) return view;
    for (NSView *child in view.subviews) { NSView *hit = ofClass(child, name, fits); if (hit) return hit; }
    return nil;
}
static NSView *offerButton(BOOL safari) {
    return ofClass(mainWindow.contentView, @"FloeOfferButton", ^BOOL(NSView *v) { return (v.frame.size.width > 100) == safari; });
}
// The card, from the bottom left corner of the window. Empty while there is none.
static NSRect card(void) {
    NSView *body = ofClass(mainWindow.contentView, @"NSVisualEffectView", ^BOOL(NSView *v) {
        return [NSStringFromClass(v.superview.class) isEqual:@"FloeOfferSheet"]; });
    return body && body.alphaValue == 1 && offerButton(YES).superview.alphaValue == 1 ? [body convertRect:body.bounds toView:nil] : NSZeroRect;
}
static void noCard(NSString *what) { until(what, ^BOOL { return offerButton(YES) == nil; }); }
// Through the queue of the app, so that everything in floe that listens hears it.
static void click(NSPoint at) {
    usleep(100000);
    onMain(^{
        for (NSNumber *type in @[@(NSEventTypeLeftMouseDown), @(NSEventTypeLeftMouseUp)])
            [NSApp postEvent:[NSEvent mouseEventWithType:type.integerValue location:at modifierFlags:0
                timestamp:NSProcessInfo.processInfo.systemUptime windowNumber:mainWindow.windowNumber
                context:nil eventNumber:0 clickCount:1 pressure:1] atStart:NO];
    });
    usleep(100000);
}
static NSRect inWindow(WKWebView *page, NSString *node) {
    NSArray *r = js(page, [NSString stringWithFormat:@"(r=>[r.x,r.y,r.width,r.height])(%@.getBoundingClientRect())", node]);
    __block NSRect at;
    onMain(^{
        double y = [r[1] doubleValue], h = [r[3] doubleValue];
        at = [page convertRect:NSMakeRect([r[0] doubleValue], page.flipped ? y : page.bounds.size.height - y - h, [r[2] doubleValue], h) toView:nil];
    });
    return at;
}
static NSPoint center(NSRect r) { return NSMakePoint(NSMidX(r), NSMidY(r)); }
// Six points under the field, from its left edge, and all of it on the page.
static void under(WKWebView *page, NSString *node, NSString *what) {
    __block NSRect at = NSZeroRect; NSRect field = NSZeroRect;
    for (int i = 0; i < 120; i++, usleep(25000)) {
        field = inWindow(page, node);
        __block BOOL in;
        onMain(^{ at = card(); in = NSContainsRect([page convertRect:page.bounds toView:nil], at); });
        if (at.size.width == 336 && in && fabs(NSMinY(field) - NSMaxY(at) - 6) <= 1 && fabs(NSMinX(field) - NSMinX(at)) <= 1) return;
    }
    fail([NSString stringWithFormat:@"%@: the card is at %@ and the field at %@", what, NSStringFromRect(at), NSStringFromRect(field)]);
}
static void offer(WKWebView *chrome) {
    pose();
    onMain(^{ keyboard(mainWindow); });
    js(chrome, [NSString stringWithFormat:@"send({go:'http://localhost:%@/passkey'});0", port]);
    check(chrome, @"active().title==='Passkey' && !active().loading");
    WKWebView *page = shown(@"Passkey");
    until(@"the page is still", ^BOOL { return page.superview.alphaValue == 1; });
    void (^ask)(void) = ^{ click(center(inWindow(page, @"key"))); };
    ask();
    under(page, @"key", @"a press on the page's own button");
    check(chrome, @"active().passkey==='offered' && getComputedStyle($('passkeys')).visibility==='hidden' && !document.body.innerText.includes('Safari')");
    check(page, @"asked===1 && !document.documentElement.outerHTML.includes('Safari')");
    expect(@"no window of its own", mainWindow.attachedSheet == nil && !mainWindow.childWindows.count);
    __block NSString *said;
    onMain(^{ said = [offerButton(YES).accessibilityLabel stringByAppendingFormat:@". %@", offerButton(YES).accessibilityHelp]; });
    printf("PASS a card under the field: \"%s\"\n", said.UTF8String);
    js(page, @"scrollBy({top:70,behavior:'instant'});0");
    under(page, @"key", @"after scrolling");
    __block NSSize was;
    onMain(^{ was = [mainWindow contentRectForFrameRect:mainWindow.frame].size; [mainWindow setContentSize:NSMakeSize(was.width - 140, was.height - 60)]; });
    check(page, @"scrollY===70");
    under(page, @"key", @"after resizing");
    onMain(^{ [mainWindow setContentSize:was]; });
    under(page, @"key", @"after resizing back");
    printf("PASS it follows the field while the page scrolls and the window is resized\n");
    onMain(^{
        [NSApp postEvent:[NSEvent keyEventWithType:NSEventTypeKeyDown location:NSZeroPoint modifierFlags:0
            timestamp:NSProcessInfo.processInfo.systemUptime windowNumber:mainWindow.windowNumber context:nil
            characters:@"\033" charactersIgnoringModifiers:@"\033" isARepeat:NO keyCode:53] atStart:NO];
    });
    noCard(@"Escape puts it away");
    check(chrome, @"active().passkey==='dismissed' && getComputedStyle($('passkeys')).visibility==='visible'");
    js(page, @"ask();0"); usleep(600000);
    __block BOOL back; onMain(^{ back = offerButton(YES) != nil; });
    expect(@"the page alone cannot bring it back", !back);
    ask();
    under(page, @"key", @"a press brings it back");
    long before = [js(page, @"pressed") longValue];
    NSRect field = inWindow(page, @"key");
    click(NSMakePoint(NSMinX(field) - 60, NSMidY(field)));
    noCard(@"a click beside it puts it away");
    check(page, ([NSString stringWithFormat:@"pressed===%ld", before + 1]));
    ask();
    under(page, @"key", @"and again");
    ask();
    check(page, @"asked===5"); usleep(500000);
    under(page, @"key", @"the same button while the card is there");
    __block NSPoint cross;
    onMain(^{ NSView *close = offerButton(NO); cross = center([close convertRect:close.bounds toView:nil]); });
    before = [js(page, @"pressed") longValue];
    click(cross);
    noCard(@"its own button puts it away");
    check(page, ([NSString stringWithFormat:@"pressed===%ld", before]));
    check(chrome, @"active().passkey==='dismissed'");
    js(page, @"swap();0");
    ask();
    under(page, @"retry", @"the button that takes the place of the pressed one");
    click(center(inWindow(page, @"retry")));
    check(page, @"asked===7"); usleep(500000);
    under(page, @"retry", @"another try");
    printf("PASS it moves on to the button that takes the place of the pressed one\n");
    printf("PASS Escape, a click beside it and its own button put it away, and only a press brings it back\n");
}

// Public page only, in the probe's temporary store. Never initiate a sign-in.
static void passkeys(WKWebView *chrome) {
    offer(chrome);
    js(chrome, @"send({go:'https://auth.openai.com/'});0");
    __block WKWebView *page;
    until(@"the OpenAI HTTPS page", ^BOOL {
        page = find(mainWindow, ^BOOL(WKWebView *v) {
            return [v.URL.host isEqual:@"auth.openai.com"] && [v.URL.scheme isEqual:@"https"] && !v.loading;
        });
        return page != nil;
    });
    check(page, @"location.origin==='https://auth.openai.com' && isSecureContext && typeof PublicKeyCredential==='function' && ['get','create'].every(n=>Function.prototype.toString.call(navigator.credentials[n]).includes('[native code]'))");
    js(page, @"Promise.all([PublicKeyCredential.isUserVerifyingPlatformAuthenticatorAvailable(),PublicKeyCredential.isConditionalMediationAvailable()]).then(x=>window.probeCaps=x);0");
    check(page, @"Array.isArray(window.probeCaps)");
    printf("PASS native WebAuthn on auth.openai.com, platform %d, conditional %d\n",
        [js(page, @"probeCaps[0]===true") boolValue], [js(page, @"probeCaps[1]===true") boolValue]);
    check(chrome, @"!$('passkeys').hidden && active().passkey==='none' && commandRows('passkey').some(row=>row[1].passkeys)");
    js(chrome, @"$('passkeys').click();0");
    check(chrome, @"active().passkey==='offered'");
    until(@"the card", ^BOOL { return card().size.width == 336; });
    // The page asks by itself. Nothing is chosen and Safari is not opened.
    js(chrome, @"send('reload');0");
    check(chrome, @"active().passkey==='none' && !active().loading");
    noCard(@"the card goes with its page");
    js(page, @"navigator.credentials.get({publicKey:{challenge:new Uint8Array(32),timeout:1000}}).catch(()=>{});0");
    check(chrome, @"active().passkey==='offered'");
    until(@"the card", ^BOOL { return card().size.width == 336; });
    printf("PASS the offer of Safari for a click on the key and for the page\n");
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
static void stepMouse(WKWebView *view, NSEventType type, double x, double y) {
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
    stepMouse(chrome, NSEventTypeLeftMouseDown, from.x, from.y);
    for (int i = 1; i <= 14; i++) stepMouse(chrome, NSEventTypeLeftMouseDragged, from.x + (x - from.x) * i / 14, from.y + (y - from.y) * i / 14);
    check(chrome, [NSString stringWithFormat:@"tiling?.shape==='top' && tiling.panes[1]===%ld", a]);
    expect(@"nothing is marked", [js(chrome, @"String(getSelection())") length] == 0);
    stepMouse(chrome, NSEventTypeLeftMouseUp, x, y);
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
    js(chrome, [NSString stringWithFormat:@"send({shelve:[%ld,{folder:state.folders[0].id}]});0", b]);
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

// Private to WebKit, and used here only to look.
@interface WKWebView (Look)
- (BOOL)_isPlayingAudio;
- (pid_t)_webProcessIdentifier;
@end
static WKWebView *toneView(void) {
    return find(mainWindow, ^BOOL(WKWebView *v) { return [v.URL.path isEqual:@"/media"]; });
}
static void opens(WKWebView *chrome, NSString *query) {
    js(chrome, [NSString stringWithFormat:@"send('new');send({go:'http://127.0.0.1:%@/media%@'});0", port, query]);
    check(chrome, @"active().url.includes('/media') && !active().loading");
    until(@"the tone is heard", ^BOOL { return toneView()._isPlayingAudio; });
}
// A closed tab is silent at once, and its view and web process go.
static void closing(WKWebView *chrome, NSString *how, NSString *before, NSString *close, BOOL hidden) {
    __weak WKWebView *left; __block pid_t process;
    @autoreleasepool {
        opens(chrome, @"");
        __block WKWebView *view;
        onMain(^{ view = toneView(); process = view._webProcessIdentifier; });
        left = view;
        view = nil;
    }
    js(chrome, [NSString stringWithFormat:@"window.tone=state.active;%@;0", before]);
    usleep(600000);
    if (hidden) cover(YES);
    NSDate *start = NSDate.date;
    js(chrome, [close stringByAppendingString:@";0"]);
    double quiet = -1, gone = -1, dead = -1;
    while (-start.timeIntervalSinceNow < 6 && (quiet < 0 || gone < 0 || dead < 0)) {
        @autoreleasepool {
            __block BOOL sounds, there;
            onMain(^{ WKWebView *v = left; there = v != nil; sounds = v._isPlayingAudio; });
            double t = -start.timeIntervalSinceNow;
            if (quiet < 0 && !sounds) quiet = t;
            if (gone < 0 && !there) gone = t;
            if (dead < 0 && kill(process, 0)) dead = t;
        }
        usleep(10000);
    }
    printf("CLOSE %-28s quiet %.2f s, view released %.2f s, web process ended %.2f s\n", how.UTF8String, quiet, gone, dead);
    if (hidden) cover(NO);
    expect([how stringByAppendingString:@": the closed tab is silent and released"], quiet >= 0 && quiet < 1 && gone >= 0);
}
static void audio(WKWebView *chrome) {
    closing(chrome, @"the tab in front", @"", @"send({close:tone})", NO);
    closing(chrome, @"a tab in the background", @"send('new')", @"send({close:tone})", NO);
    closing(chrome, @"a tile of a split", @"send('split')", @"send({close:tone})", NO);
    closing(chrome, @"all tabs", @"", @"send('closeAll')", NO);
    closing(chrome, @"in front, window covered", @"", @"send({close:tone})", YES);
    // The buttons of the mini player, on a page and on one embedded in it.
    for (NSString *query in @[@"", @"?embed"]) {
        BOOL embed = query.length > 0;
        opens(chrome, query);
        js(chrome, @"window.tone=state.active;send('new');0");
        check(chrome, @"state.sound?.id===tone && state.sound.playing && !$('player').hidden && active().url==='about:blank'");
        __block WKWebView *page; onMain(^{ page = toneView(); });
        js(chrome, @"$('player').querySelector('.mute').click();0");
        check(chrome, @"state.sound.muted");
        usleep(1500000);
        check(chrome, @"!!state.sound && state.sound.playing");
        js(chrome, @"$('player').querySelector('.mute').click();0");
        check(chrome, @"!state.sound.muted");
        if (!embed) {
            js(chrome, @"$('player').querySelector('.next').click();0");
            check(page, @"skipped===1");
            check(chrome, @"$('player').querySelector('.label').textContent==='Second tone'");
        }
        js(chrome, @"$('player').querySelector('.toggle').click();0");
        until(@"the tone is paused", ^BOOL { return !page._isPlayingAudio; });
        if (!embed) {
            usleep(1500000);
            check(chrome, @"state.sound && !state.sound.playing && !$('player').hidden");
            js(chrome, @"$('player').querySelector('.toggle').click();0");
            until(@"the tone plays again", ^BOOL { return page._isPlayingAudio; });
            check(chrome, @"state.sound.playing");
            js(chrome, @"$('player').querySelector('.jump').click();0");
            check(chrome, @"state.active===tone");
        }
        js(chrome, @"send({close:tone});0");
        check(chrome, @"!state.sound && $('player').hidden");
        printf("PASS mini player on %s\n", embed ? "an embedded player: mute, pause" : "a page: mute, next, pause, play, icon");
    }
    closing(chrome, @"in a split, window covered", @"send('split')", @"send({close:tone})", YES);
}

__attribute__((constructor)) static void begin(void) {
    if (!(port = NSProcessInfo.processInfo.environment[@"FLOE_PORT"])) return;
    // A window manager that tiles the screen leaves dialogs the size they are.
    method_setImplementation(class_getInstanceMethod(NSWindow.class, @selector(accessibilitySubrole)), (IMP)dialog);
    whenReady(^(WKWebView *chrome) {
        method_setImplementation(class_getInstanceMethod(NSWindow.class, @selector(occlusionState)), (IMP)maybeCovered);
        NSString *mode = NSProcessInfo.processInfo.environment[@"FLOE_LIVE"];
        if ([mode isEqual:@"passkeys"]) { passkeys(chrome); fflush(stdout); _exit(0); }
        if ([mode isEqual:@"pictures"]) { pose(); pictures(chrome); fflush(stdout); _exit(0); }
        if ([mode isEqual:@"audio"]) { audio(chrome); fflush(stdout); _exit(0); }
        panes(chrome);
        lifecycle(chrome, @"school", @"Personal");
        js(chrome, @"send({addWorkspace:['work',null]});0");
        check(chrome, @"state.spaces.at(-1)[1]==='work' && state.current===state.spaces.at(-1)[0]");
        lifecycle(chrome, @"work", @"a container");
        pose();
        editing(chrome);
        offer(chrome);
        pictures(chrome);
        if ([mode isEqual:@"live"]) live(chrome);
        js(chrome, @"send({deleteContainer:state.current});0");
        check(chrome, @"state.spaces.length===1");
        sleep(1);
        fflush(stdout);
        _exit(0);
    });
}
