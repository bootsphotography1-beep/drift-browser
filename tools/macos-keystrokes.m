// Types into floe and looks at where every key ends up. Run macos-keystrokes.sh.
//
// The keys are the events that the window server makes for a keyboard, put in the
// queue of the app itself. So they take the way of a real key from there on, also
// the way back from WebKit when a page has no use for one.
#import "macos-probe.h"

// The app never becomes active, so the window with the keyboard is named here.
// Paste reads a pasteboard of this run and not the one of whoever uses the Mac.
static NSPasteboard *board;
static id inFront(id self, SEL name) { return mainWindow; }
static BOOL always(id self, SEL name) { return YES; }
static BOOL isFront(id self, SEL name) { return self == mainWindow; }
static id general(id self, SEL name) { return board; }
static id (*anyBoard)(id, SEL, NSString *);
static id named(id self, SEL name, NSString *which) {
    return [which isEqual:NSPasteboardNameGeneral] ? board : anyBoard(self, name, which);
}

// Counts key presses as the app takes them out of its queue, and not those WebKit sends again.
static void (*sendEvent)(id, SEL, NSEvent *);
static NSMutableArray *taken;
static void counted(id self, SEL name, NSEvent *e) {
    if (e.type == NSEventTypeKeyDown && [taken indexOfObjectIdenticalTo:e] == NSNotFound) [taken addObject:e];
    sendEvent(self, name, e);
}

static WKWebView *chrome, *page;
static int wrong, pressed;
static long home;

// "cmd+l" and "alt+e" are shortcuts, "G" is a shifted letter.
static void key(NSString *what) {
    static NSDictionary *codes;
    if (!codes) codes = @{@"b": @11, @"e": @14, @"g": @5, @"h": @4, @"i": @34, @"j": @38, @"k": @40, @"l": @37, @"n": @45, @"t": @17, @"u": @32, @"v": @9, @"o": @31};
    NSString *letter = [what componentsSeparatedByString:@"+"].lastObject, *low = letter.lowercaseString;
    CGEventFlags flags = [what hasPrefix:@"cmd+"] ? kCGEventFlagMaskCommand : [what hasPrefix:@"alt+"] ? kCGEventFlagMaskAlternate
        : [letter isEqual:low] ? 0 : kCGEventFlagMaskShift;
    CGEventSourceRef source = CGEventSourceCreate(kCGEventSourceStatePrivate);
    for (int down = 1; down >= 0; down--) {
        CGEventRef e = CGEventCreateKeyboardEvent(source, [codes[low] intValue], down);
        CGEventSetFlags(e, flags);
        NSEvent *event = [NSEvent eventWithCGEvent:e];
        CFRelease(e);
        dispatch_async(dispatch_get_main_queue(), ^{ [NSApp postEvent:event atStart:NO]; });
    }
    CFRelease(source);
    pressed++;
}
static NSArray *spell(NSString *text) {
    NSMutableArray *keys = [NSMutableArray new];
    for (NSUInteger n = 0; n < text.length; n++) [keys addObject:[text substringWithRange:NSMakeRange(n, 1)]];
    return keys;
}

// `stall` keeps the main thread busy for so long while the keys arrive.
typedef struct { int gap, stall, swing; } Pace;
static void type(NSArray *keys, Pace pace) {
    if (pace.stall) dispatch_async(dispatch_get_main_queue(), ^{ usleep(pace.stall * 1000); });
    for (NSString *one in keys) {
        key(one);
        int gap = pace.gap + (pace.swing ? (int)(random() % pace.swing) : 0);
        if (gap) usleep(gap * 1000);
    }
    until(@"every key taken", ^BOOL { return (int)taken.count >= pressed; });
}

// What it says once it says it for a while.
static NSString *settled(NSString *(^read)(void), NSString *want) {
    NSString *last; int same = 0;
    for (int n = 0; n < 60; n++) {
        NSString *now = read();
        same = [now isEqual:last] ? same + 1 : 0;
        last = now;
        if (same >= ([last isEqual:want] ? 6 : 18)) break;
        usleep(45000);
    }
    return last;
}
static WKWebView *palette(void) {
    __block WKWebView *view;
    onMain(^{ view = find(mainWindow, ^BOOL(WKWebView *v) { return v != chrome && !v.hidden && [v.title isEqual:@"floe"]; }); });
    return view;
}
static NSString *text(id value) { return [value isKindOfClass:NSString.class] ? value : @"nothing"; }
static NSString *in(NSString *place) {
    if ([place isEqual:@"address"]) return text(js(chrome, @"document.activeElement===address?address.value:'no focus'"));
    if ([place isEqual:@"start"]) return text(js(chrome, @"state.active===before?'no new tab':views.find(v=>v.id===state.active)?.page?.querySelector('input')?.value"));
    if ([place isEqual:@"page"]) return text(js(page, @"plain.value"));
    WKWebView *view = palette();
    return view ? text(js(view, @"typeof mode==='string'&&mode==='commands'?address.value:'not open'")) : @"not open";
}

// Back on the page, with the keyboard in one of its fields or in none.
static void rest(NSString *field) {
    WKWebView *view = palette();
    if (view) {
        js(view, @"finish();0");
        until(@"the palette is gone", ^BOOL { return view.hidden; });
    }
    js(chrome, [NSString stringWithFormat:@"finish();before=%ld;if(state.active!==before){send({close:state.active});send({select:before})};0", home]);
    check(chrome, [NSString stringWithFormat:@"state.active===%ld && !mode", home]);
    usleep(80000);
    onMain(^{ [mainWindow makeFirstResponder:page]; });
    js(page, [NSString stringWithFormat:@"document.activeElement.blur();plain.value='';%@;0", field.length ? [field stringByAppendingString:@".focus()"] : @"0"]);
    usleep(60000);
}
static void verdict(NSString *what, NSString *got, NSString *want) {
    BOOL yes = [got isEqual:want];
    wrong += !yes;
    printf("%s %s%s\n", yes ? "PASS" : "FAIL", what.UTF8String, yes ? "" : [NSString stringWithFormat:@" -> \"%@\"", got].UTF8String);
}
// Presses `open` and then `keys`, and wants all of them in `place` and none in the page.
static void typed(NSString *open, NSString *place, NSArray *keys, NSString *want, Pace pace) {
    BOOL inPage = [place isEqual:@"page"];
    rest(inPage ? @"plain" : @"");
    type(inPage ? keys : [[open componentsSeparatedByString:@" "] arrayByAddingObjectsFromArray:keys], pace);
    NSString *got = settled(^{ return in(place); }, want);
    if (!inPage && [in(@"page") length]) got = [got stringByAppendingFormat:@"\" and in the page \"%@", in(@"page")];
    verdict([NSString stringWithFormat:@"%@, %@, gap %d%@", inPage ? @"page field" : open, [keys componentsJoinedByString:@""], pace.gap,
        pace.stall ? [NSString stringWithFormat:@", busy for %d", pace.stall] : @""], got, want);
}

// Types into an editor of composer.html that has the keyboard, or that gets it from the first key.
static void written(NSString *what, NSString *start, NSString *editor, NSArray *keys, NSString *want, Pace pace) {
    rest(@"");
    js(page, [NSString stringWithFormat:@"rest('%@');0", start]);
    usleep(60000);
    type(keys, pace);
    NSString *got = settled(^{ return text(js(page, [NSString stringWithFormat:@"read(%@)", editor])); }, want);
    verdict([NSString stringWithFormat:@"%@, %@, gap %d%@", what, [keys componentsJoinedByString:@""], pace.gap,
        pace.stall ? [NSString stringWithFormat:@", busy for %d", pace.stall] : @""], got, want);
}
// What the Japanese input method does to the view with the keyboard.
static void compose(void) {
    for (NSString *part in @[@"\uff4e", @"\u306b", @"\u306b\u307b", @"\u306b\u307b\u3093"]) {
        onMain(^{ [(id<NSTextInputClient>)mainWindow.firstResponder setMarkedText:part
            selectedRange:NSMakeRange(part.length, 0) replacementRange:NSMakeRange(NSNotFound, 0)]; });
        usleep(30000);
    }
    onMain(^{ [(id<NSTextInputClient>)mainWindow.firstResponder insertText:@"\u65e5\u672c" replacementRange:NSMakeRange(NSNotFound, 0)]; });
}
// An editor may cancel what WebKit wants to insert and write the letter itself, as the
// one on X does. WebKit then takes the key for unused and sends it through floe again.
static void editors(void) {
    NSDictionary *kinds = @{@"draft": @"cancels textInput (X)", @"modern": @"cancels beforeinput", @"drawn": @"cancels keypress",
        @"simple": @"plain contenteditable", @"plain": @"textarea"};
    Pace paces[] = {{60, 0}, {0, 0}, {90, 350}};
    for (NSString *one in @[@"draft", @"modern", @"drawn", @"simple", @"plain"]) {
        for (int p = 0; p < 3; p++) {
            NSString *word = p ? @"github" : @"Github";
            written(kinds[one], one, one, spell(word), word, paces[p]);
            verdict([kinds[one] stringByAppendingString:@", key presses that the page hears"], [js(page, @"downs") description], @"6");
        }
        written(kinds[one], one, one, @[@"alt+e", @"e", @"g", @"o"], @"\u00e9go", paces[0]);
        onMain(^{ [board clearContents]; [board setString:@"floe.test/github" forType:NSPasteboardTypeString]; });
        written(kinds[one], one, one, @[@"cmd+v", @"g", @"o"], @"floe.test/githubgo", paces[0]);
        rest(@"");
        js(page, [NSString stringWithFormat:@"rest('%@');0", one]);
        usleep(60000);
        compose();
        usleep(60000);
        type(spell(@"go"), paces[0]);
        verdict([kinds[one] stringByAppendingString:@", Japanese, then go"],
            settled(^{ return text(js(page, [NSString stringWithFormat:@"read(%@)", one])); }, @"\u65e5\u672cgo"), @"\u65e5\u672cgo");
    }
    // Single keys are shortcuts of the page while nobody writes, and letters while somebody does.
    for (int p = 0; p < 2; p++) {
        written(@"page shortcuts write nothing", @"", @"draft", spell(@"jkljk"), @"", paces[p]);
        verdict(@"page shortcuts, once each", text(js(page, @"moves.join('')")), @"jkljk");
        written(@"n opens the composer", @"", @"draft", spell(@"njkl"), @"jkl", paces[p]);
        verdict(@"no shortcuts while writing", text(js(page, @"moves.join('')")), @"");
    }
}

__attribute__((constructor)) static void start(void) {
    setvbuf(stdout, NULL, _IONBF, 0);
    taken = [NSMutableArray new];
    dispatch_after(dispatch_time(DISPATCH_TIME_NOW, 110 * NSEC_PER_SEC), dispatch_get_global_queue(0, 0), ^{ fail(@"took too long"); });
    port = NSProcessInfo.processInfo.environment[@"FLOE_PORT"];
    whenReady(^(WKWebView *view) {
        chrome = view;
        onMain(^{
            for (NSString *name in @[@"keyWindow", @"mainWindow"])
                method_setImplementation(class_getInstanceMethod(NSApplication.class, NSSelectorFromString(name)), (IMP)inFront);
            method_setImplementation(class_getInstanceMethod(NSApplication.class, @selector(isActive)), (IMP)always);
            method_setImplementation(class_getInstanceMethod(NSWindow.class, @selector(isKeyWindow)), (IMP)isFront);
            sendEvent = (void *)method_setImplementation(class_getInstanceMethod(NSApp.class, @selector(sendEvent:)), (IMP)counted);
            board = [NSPasteboard pasteboardWithUniqueName];
            Class boards = object_getClass(NSPasteboard.class);
            method_setImplementation(class_getInstanceMethod(boards, @selector(generalPasteboard)), (IMP)general);
            anyBoard = (void *)method_setImplementation(class_getInstanceMethod(boards, @selector(pasteboardWithName:)), (IMP)named);
            [mainWindow becomeKeyWindow];
        });
        NSString *part = NSProcessInfo.processInfo.environment[@"FLOE_LIVE"];
        NSString *site = [part isEqual:@"editors"] ? @"Composer" : @"Fields";
        js(chrome, [NSString stringWithFormat:@"window.before=0;send({go:'http://127.0.0.1:%@/%@'});0", port, site.lowercaseString]);
        check(chrome, [NSString stringWithFormat:@"active().title==='%@' && !active().loading", site]);
        until(@"page", ^BOOL { page = find(mainWindow, ^BOOL(WKWebView *v) { return [v.title isEqual:site] && !v.hiddenOrHasHiddenAncestor; }); return page != nil; });
        home = [js(chrome, @"state.active") longValue];
        usleep(500000);

        NSArray *ways = @[@[@"cmd+k", @"palette"], @[@"cmd+l", @"address"], @[@"cmd+t", @"start"], @[@"", @"page"]];
        if ([part isEqual:@"editors"]) {
            editors();
            onMain(^{ [board releaseGlobally]; });
            printf("%d wrong\n", wrong);
            _exit(wrong ? 1 : 0);
        }
        if (part.length) {
            // Every pace that a hand and a busy Mac can make up, for three quarters of a minute.
            unsigned seed = part.intValue ?: arc4random();
            srandom(seed);
            double end = NSProcessInfo.processInfo.systemUptime + 45;
            for (int n = 0; NSProcessInfo.processInfo.systemUptime < end; n++) {
                NSArray *way = ways[n % 4];
                NSString *word = random() % 2 ? @"github" : @"Github";
                Pace pace = {(int)(random() % 40), random() % 3 ? (int)(random() % 300) : 0, 1 + (int)(random() % 90)};
                typed(way[0], way[1], spell(word), word, pace);
            }
            onMain(^{ [board releaseGlobally]; });
            printf("%d wrong, seed %u\n", wrong, seed);
            _exit(wrong ? 1 : 0);
        }
        // Unhurried, everything at once, and at speed while the app is busy.
        Pace paces[] = {{60, 0}, {0, 0}, {90, 350}};
        for (int p = 0; p < 3; p++)
            for (NSArray *way in ways)
                for (NSString *word in @[@"github", @"Github"]) typed(way[0], way[1], spell(word), word, paces[p]);
        typed(@"cmd+k cmd+l", @"address", spell(@"github"), @"github", paces[0]);
        typed(@"cmd+l cmd+k", @"palette", spell(@"github"), @"github", paces[0]);
        for (NSArray *way in ways) typed(way[0], way[1], @[@"alt+e", @"e", @"g", @"o"], @"\u00e9go", paces[0]);
        onMain(^{ [board clearContents]; [board setString:@"https://floe.test/github" forType:NSPasteboardTypeString]; });
        for (int p = 0; p < 2; p++)
            for (NSArray *way in ways) typed(way[0], way[1], @[@"cmd+v"], @"https://floe.test/github", paces[p]);

        for (NSArray *way in ways) {
            rest([way[1] isEqual:@"page"] ? @"plain" : @"");
            if ([way[0] length]) type(@[way[0]], paces[0]);
            usleep(700000);
            compose();
            type(spell(@"go"), paces[0]);
            NSString *want = @"\u65e5\u672cgo", *place = way[1];
            verdict([NSString stringWithFormat:@"%@, Japanese, then go", [way[0] length] ? way[0] : @"page field"], settled(^{ return in(place); }, want), want);
        }

        // Without a field the letters belong to the page, once each, and to nobody else.
        rest(@"");
        js(page, @"window.heard='';addEventListener('keydown',e=>heard+=e.key);0");
        NSString *address = js(chrome, @"address.value");
        type(spell(@"github"), paces[0]);
        verdict(@"no field, heard by the page", settled(^{ return text(js(page, @"heard")); }, @"github"), @"github");
        verdict(@"no field, the address stays", js(chrome, @"address.value"), address);
        onMain(^{ [board releaseGlobally]; });
        printf("%d wrong\n", wrong);
        _exit(wrong ? 1 : 0);
    });
}
