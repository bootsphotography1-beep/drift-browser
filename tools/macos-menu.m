// Looks at the menu bar of floe and picks its items. Run macos-menu.sh.
#import "macos-probe.h"

// The app never becomes active, so the window with the keyboard is named here.
static NSWindow *front;
static id dialog(id self, SEL name) { return NSAccessibilityDialogSubrole; }
static id inFront(id self, SEL name) { return front; }
static BOOL always(id self, SEL name) { return YES; }
static BOOL isFront(id self, SEL name) { return self == front; }
static void pose(void) {
    onMain(^{
        front = mainWindow;
        for (NSString *name in @[@"keyWindow", @"mainWindow"])
            method_setImplementation(class_getInstanceMethod(NSApplication.class, NSSelectorFromString(name)), (IMP)inFront);
        method_setImplementation(class_getInstanceMethod(NSApplication.class, @selector(isActive)), (IMP)always);
        method_setImplementation(class_getInstanceMethod(NSWindow.class, @selector(isKeyWindow)), (IMP)isFront);
    });
}
static void keyboard(NSWindow *window) { onMain(^{ front = window; }); }

static NSMenu *menu(NSString *title) {
    for (NSMenuItem *head in NSApp.mainMenu.itemArray)
        if ([head.submenu.title isEqual:title]) return head.submenu;
    fail([@"no menu " stringByAppendingString:title]);
    return nil;
}
static NSMenuItem *item(NSString *in, NSString *title) {
    NSMenuItem *found = [menu(in) itemWithTitle:title];
    if (!found) fail([NSString stringWithFormat:@"no %@ in %@", title, in]);
    return found;
}
static BOOL enabled(NSString *in, NSString *title) {
    __block BOOL yes;
    onMain(^{ [menu(in) update]; yes = item(in, title).enabled; });
    return yes;
}
static void pick(NSString *in, NSString *title) {
    until([title stringByAppendingString:@" can be picked"], ^BOOL { [menu(in) update]; return item(in, title).enabled; });
    onMain(^{ [menu(in) performActionForItemAtIndex:[menu(in) indexOfItem:item(in, title)]]; });
}
// The event that the window server makes for a keyboard. AppKit reads the keys of a
// menu from that, and leaves an event made from letters alone.
static void press_key(int code, CGEventFlags flags) {
    onMain(^{
        CGEventSourceRef source = CGEventSourceCreate(kCGEventSourceStatePrivate);
        CGEventRef e = CGEventCreateKeyboardEvent(source, code, true);
        CGEventSetFlags(e, kCGEventFlagMaskCommand | flags);
        [NSApp postEvent:[NSEvent eventWithCGEvent:e] atStart:NO];
        CFRelease(e); CFRelease(source);
    });
}
enum { I = 34, T = 17, W = 13 };
static void pass(NSString *what) { printf("PASS %s\n", what.UTF8String); fflush(stdout); }

static WKWebView *shownPage(NSString *title) {
    __block WKWebView *page;
    until([@"the page " stringByAppendingString:title], ^BOOL {
        page = find(mainWindow, ^BOOL(WKWebView *v) { return [v.title isEqual:title] && !v.hiddenOrHasHiddenAncestor; });
        return page != nil; });
    return page;
}
static void go(WKWebView *chrome, NSString *path, NSString *title) {
    js(chrome, [NSString stringWithFormat:@"send({go:'http://127.0.0.1:%@/%@'});0", port, path]);
    check(chrome, [NSString stringWithFormat:@"active().title==='%@' && !active().loading", title]);
}
static long tabs(WKWebView *chrome) { return [js(chrome, @"state.tabs.length") longValue]; }

static void bar(void) {
    NSArray *want = @[@"floe", @"File", @"Edit", @"View", @"History", @"Window", @"Help"];
    onMain(^{
        NSMutableArray *titles = [NSMutableArray new];
        NSMutableDictionary *keys = [NSMutableDictionary new];
        for (NSMenuItem *head in NSApp.mainMenu.itemArray) {
            [titles addObject:head.submenu.title];
            printf("  %s:", head.submenu.title.UTF8String);
            for (NSMenuItem *one in head.submenu.itemArray) {
                printf(" %s%s", one.separatorItem ? "|" : one.title.UTF8String, one.separatorItem ? "" : ",");
                if (!one.keyEquivalent.length || one.hidden || one.alternate) continue;
                NSString *key = [NSString stringWithFormat:@"%@ %lu", one.keyEquivalent, one.keyEquivalentModifierMask];
                expect([NSString stringWithFormat:@"%@ and %@ share a key", one.title, keys[key]], !keys[key]);
                keys[key] = one.title;
            }
            printf("\n");
        }
        expect([NSString stringWithFormat:@"the menu bar is %@", [titles componentsJoinedByString:@", "]], [titles isEqual:want]);
        expect(@"AppKit knows the Window and Help menus", NSApp.windowsMenu == menu(@"Window") && NSApp.helpMenu == menu(@"Help"));
        for (NSMenuItem *head in NSApp.mainMenu.itemArray) for (NSMenuItem *one in head.submenu.itemArray)
            expect(@"Widgets stay out of the menus", ![one.title.lowercaseString containsString:@"widget"]);
    });
    pass(@"seven menus, and no key is in them twice");
}

static NSWindow *inspector(void) {
    for (NSWindow *window in NSApp.windows)
        if (window != mainWindow && window.visible && (window.styleMask & NSWindowStyleMaskClosable)
            && ([window.title containsString:@"Inspector"] || [NSStringFromClass(window.class) containsString:@"Inspector"]
                || [NSStringFromClass([window.delegate class]) containsString:@"Inspector"])) return window;
    return nil;
}
@interface WKPreferences (Probe)
- (BOOL)_developerExtrasEnabled;
@end

static void work(WKWebView *chrome) {
    pose();
    bar();
    js(chrome, @"send('new');0");
    check(chrome, @"active().url==='about:blank'");
    for (NSString *title in @[@"Reload Page", @"Zoom In", @"Actual Size", @"Developer Tools"])
        until([title stringByAppendingString:@" is off on a new tab"], ^BOOL { [menu(@"View") update]; return !item(@"View", title).enabled; });
    expect(@"Back is off on a new tab", !enabled(@"History", @"Back"));
    pass(@"items that need a page are off on a new tab");

    go(chrome, @"site", @"Site");
    long count = tabs(chrome), home = [js(chrome, @"state.active") longValue];
    pick(@"File", @"New Tab");
    check(chrome, [NSString stringWithFormat:@"state.tabs.length===%ld && active().url==='about:blank'", count + 1]);
    pick(@"File", @"Close Tab");
    check(chrome, [NSString stringWithFormat:@"state.tabs.length===%ld", count]);
    js(chrome, [NSString stringWithFormat:@"send({select:%ld});0", home]);
    check(chrome, [NSString stringWithFormat:@"state.active===%ld", home]);
    pick(@"File", @"Close Tab");
    check(chrome, [NSString stringWithFormat:@"!state.tabs.some(t=>t.id===%ld) && state.canRestore", home]);
    pick(@"File", @"Reopen Closed Tab");
    check(chrome, @"active().title==='Site' && !active().loading && !state.canRestore");
    until(@"nothing is left to reopen", ^BOOL { [menu(@"File") update]; return !item(@"File", @"Reopen Closed Tab").enabled; });
    pick(@"File", @"Open Location…");
    check(chrome, @"document.activeElement===address");
    pass(@"File: new, close, reopen and location");

    WKWebView *page = shownPage(@"Site");
    js(page, @"window.mark=1;0");
    pick(@"View", @"Reload Page");
    check(page, @"window.mark===undefined && document.readyState==='complete'");
    double (^zoom)(void) = ^double { __block double z; onMain(^{ z = page.pageZoom * page.magnification; }); return z; };
    pick(@"View", @"Zoom In"); until(@"larger", ^BOOL { return page.pageZoom * page.magnification > 1.05; });
    pick(@"View", @"Actual Size"); until(@"as before", ^BOOL { return fabs(page.pageZoom * page.magnification - 1) < .01; });
    pick(@"View", @"Zoom Out"); until(@"smaller", ^BOOL { return page.pageZoom * page.magnification < .95; });
    pick(@"View", @"Actual Size"); until(@"as before again", ^BOOL { return fabs(page.pageZoom * page.magnification - 1) < .01; });
    expect(@"zoom is reset", fabs(zoom() - 1) < .01);
    NSString *rail = js(chrome, @"railMode");
    pick(@"View", @"Toggle Sidebar"); check(chrome, [NSString stringWithFormat:@"railMode!=='%@'", rail]);
    pick(@"View", @"Toggle Sidebar"); check(chrome, [NSString stringWithFormat:@"railMode==='%@'", rail]);
    pass(@"View: reload, zoom and sidebar");

    expect(@"Forward is off", !enabled(@"History", @"Forward"));
    go(chrome, @"fields", @"Fields");
    pick(@"History", @"Back"); check(chrome, @"active().title==='Site' && !active().loading");
    pick(@"History", @"Forward"); check(chrome, @"active().title==='Fields' && !active().loading");
    pick(@"History", @"Search Tabs and History…");
    __block WKWebView *palette;
    until(@"the palette", ^BOOL { palette = find(mainWindow, ^BOOL(WKWebView *v) { return v != chrome && !v.hidden && [v.title isEqual:@"floe"]; }); return palette != nil; });
    check(palette, @"typeof mode==='string' && mode==='commands'");
    js(palette, @"finish();0");
    until(@"the palette is gone", ^BOOL { return palette.hidden; });
    pass(@"History: back, forward and search");

    // The other keys go to the menu itself, and act once.
    page = shownPage(@"Fields");
    onMain(^{ [mainWindow makeFirstResponder:page]; });
    count = tabs(chrome);
    press_key(T, 0);
    check(chrome, [NSString stringWithFormat:@"state.tabs.length===%ld && active().url==='about:blank'", count + 1]);
    usleep(400000);
    expect(@"Command-T opens one tab", tabs(chrome) == count + 1);
    press_key(W, 0);
    check(chrome, [NSString stringWithFormat:@"state.tabs.length===%ld && state.canRestore", count]);
    press_key(T, kCGEventFlagMaskShift);
    check(chrome, [NSString stringWithFormat:@"state.tabs.length===%ld && !state.canRestore", count + 1]);
    usleep(400000);
    expect(@"Shift-Command-T opens one tab", tabs(chrome) == count + 1);
    press_key(W, 0);
    check(chrome, [NSString stringWithFormat:@"state.tabs.length===%ld", count]);
    pass(@"keys: T, W and Shift-T act once");

    js(chrome, [NSString stringWithFormat:@"send({select:state.tabs.find(t=>t.title==='Fields').id});0"]);
    check(chrome, @"active().title==='Fields' && !active().loading");
    page = shownPage(@"Fields");
    onMain(^{ [mainWindow makeFirstResponder:page]; });
    BOOL debug = [NSProcessInfo.processInfo.environment[@"FLOE_LIVE"] isEqual:@"debug"];
    __block NSRect frame;
    onMain(^{ frame = page.frame;
        expect(@"no page can be inspected before", debug || (!page.inspectable && !page.configuration.preferences._developerExtrasEnabled)); });
    press_key(I, kCGEventFlagMaskAlternate);
    until(@"the inspector is in a window of its own", ^BOOL { return inspector() != nil; });
    usleep(500000);
    onMain(^{
        expect(@"the page stays where it was", NSEqualRects(frame, page.frame));
        expect(@"nobody else can inspect it", debug || !page.inspectable);
        expect(@"floe itself cannot be inspected", debug || (!chrome.inspectable && !chrome.configuration.preferences._developerExtrasEnabled));
    });
    count = tabs(chrome);
    __block NSWindow *tool; onMain(^{ tool = inspector(); });
    keyboard(tool);
    expect(@"New Tab is off in the inspector", !enabled(@"File", @"New Tab"));
    press_key(W, 0);
    until(@"Command-W closes the inspector", ^BOOL { return inspector() == nil; });
    keyboard(mainWindow);
    expect(@"and no tab", tabs(chrome) == count);
    pick(@"View", @"Developer Tools"); until(@"the inspector again", ^BOOL { return inspector() != nil; });
    usleep(500000);
    pick(@"View", @"Developer Tools"); until(@"the menu closes it", ^BOOL { return inspector() == nil; });
    onMain(^{ expect(@"nothing stays open to inspection", debug || !page.configuration.preferences._developerExtrasEnabled); });
    pass(@"Developer Tools: one page, own window, closed again");

    go(chrome, @"site", @"Site");
    page = shownPage(@"Site");
    js(page, @"sized.onclick=()=>popup=open('/fields','fields',size);0");
    press(page, 20, 25);
    until(@"a popup", ^BOOL { return popupWindow() != nil; });
    __block NSWindow *popup; onMain(^{ popup = popupWindow(); });
    keyboard(popup);
    for (NSArray *one in @[@[@"File", @"New Tab"], @[@"File", @"Reopen Closed Tab"], @[@"View", @"Reload Page"], @[@"View", @"Developer Tools"], @[@"History", @"Back"]])
        expect([one[1] stringByAppendingString:@" is off in a popup"], !enabled(one[0], one[1]));
    count = tabs(chrome);
    press_key(T, 0);
    usleep(400000);
    expect(@"Command-T does nothing in a popup", tabs(chrome) == count);
    pick(@"File", @"Close Tab");
    until(@"the popup is gone", ^BOOL { return popupWindow() == nil; });
    keyboard(mainWindow);
    expect(@"the tab stays", tabs(chrome) == count);
    pass(@"a popup: Close Tab closes it, the rest is off");

    pick(@"View", @"Toggle Split View"); usleep(300000);
    pick(@"Window", @"Downloads"); usleep(500000);
    pick(@"floe", @"Settings…"); check(chrome, @"active().url==='floe:settings'");
    pick(@"Help", @"Commands and Shortcuts");
    check(chrome, @"!document.querySelector('[data-section=commands]').hidden && document.querySelectorAll('.command-group').length>5");
    pick(@"Help", @"Replay the Tour"); check(chrome, @"state.setup");
    until(@"the tour keeps New Tab", ^BOOL { [menu(@"File") update]; return !item(@"File", @"New Tab").enabled && item(@"File", @"Open Location…").enabled; });
    pass(@"Window, Settings and Help, and the tour keeps the rest");
}

__attribute__((constructor)) static void begin(void) {
    if (!(port = NSProcessInfo.processInfo.environment[@"FLOE_PORT"])) return;
    // A window manager that tiles the screen leaves dialogs the size they are.
    method_setImplementation(class_getInstanceMethod(NSWindow.class, @selector(accessibilitySubrole)), (IMP)dialog);
    whenReady(^(WKWebView *chrome) {
        work(chrome);
        fflush(stdout);
        _exit(0);
    });
}
