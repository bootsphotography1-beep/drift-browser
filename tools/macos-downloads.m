// Run with tools/macos-downloads.sh. Loaded into a debug build of floe, it
// presses the links of tools/fixtures/files.html with real events. Nothing is
// opened: what floe hands to the system is written down instead.
#import "macos-probe.h"
#import <sys/xattr.h>

static NSString *folder;
static NSURL *opened;
static NSArray<NSURL *> *shown;
static BOOL openURL(id self, SEL name, NSURL *url) { opened = url; return YES; }
static void showURLs(id self, SEL name, NSArray *urls) { shown = urls; }

static NSString *format(NSString *text, ...) {
    va_list rest;
    va_start(rest, text);
    NSString *full = [[NSString alloc] initWithFormat:text arguments:rest];
    va_end(rest);
    return full;
}
static void gate(NSString *way) {
    [NSData dataWithContentsOfURL:[NSURL URLWithString:format(@"http://127.0.0.1:%@/gate/%@", port, way)]];
}
static NSArray *onDisk(void) {
    return [[NSFileManager.defaultManager contentsOfDirectoryAtPath:folder error:nil]
        sortedArrayUsingSelector:@selector(compare:)] ?: @[];
}
static NSString *at(NSString *name) { return [folder stringByAppendingPathComponent:name]; }
static WKWebView *visit(WKWebView *chrome) {
    js(chrome, format(@"send({go:'http://127.0.0.1:%@/files'});0", port));
    check(chrome, @"active().title==='Files' && !active().loading");
    __block WKWebView *page;
    until(@"the page", ^BOOL { page = find(mainWindow, ^BOOL(WKWebView *v) {
        return [v.title isEqual:@"Files"] && !v.hiddenOrHasHiddenAncestor; }); return page != nil; });
    return page;
}
static void get(WKWebView *page, NSString *link) {
    js(page, format(@"document.getElementById('%@').scrollIntoView();0", link));
    double y = [js(page, format(@"document.getElementById('%@').getBoundingClientRect().y+20", link)) doubleValue];
    press(page, 20, y);
}
static void newest(WKWebView *chrome, NSString *name, NSString *state) {
    check(chrome, format(@"downloads.list[0]?.name==='%@' && downloads.list[0].state==='%@'", name, state));
}
static void half(WKWebView *chrome) { check(chrome, @"downloads.list[0].state==='in_progress' && downloads.list[0].received===524288"); }

static void first(WKWebView *chrome) {
    check(chrome, @"downloads.list.length===0 && $('downloads').closest('#foot')");
    js(chrome, @"send('closeAll');0");
    check(chrome, @"state.tabs.length===1");
    WKWebView *page = visit(chrome);
    gate(@"shut");
    for (NSArray *one in @[@[@"attached", @"report.pdf"], @[@"attached", @"report (1).pdf"], @[@"named", @"notes.txt"],
                           @[@"blob", @"made.txt"], @[@"data", @"table.csv"]]) {
        get(page, one[0]);
        newest(chrome, one[1], @"completed");
        NSData *data = [NSData dataWithContentsOfFile:at(one[1])];
        expect(format(@"%@ is whole", one[1]), data.length && data.length == [js(chrome, @"downloads.list[0].received") unsignedLongValue]);
        expect(format(@"%@ is quarantined", one[1]),
            getxattr(at(one[1]).fileSystemRepresentation, "com.apple.quarantine", NULL, 0, 0, 0) > 0);
    }
    get(page, @"sly");
    check(chrome, @"downloads.list.length===6 && downloads.list[0].state==='completed'");
    NSString *sly = js(chrome, @"downloads.list[0].name");
    expect(sly, onDisk().count == 6 && [onDisk() containsObject:sly] && ![sly containsString:@"/"] && ![sly hasPrefix:@"."]);
    expect(@"blob", [[NSString stringWithContentsOfFile:at(@"made.txt") encoding:4 error:nil] isEqual:@"made in the page"]);
    expect(@"the page stays", [js(page, @"location.pathname") isEqual:@"/files"]);
    printf("PASS attachment, download attribute, blob, data, collision, safe name, quarantine: %s\n",
        [onDisk() componentsJoinedByString:@", "].UTF8String);

    get(page, @"slow");
    half(chrome);
    check(chrome, @"$('downloads').matches('.busy') && $('downloads').title==='Downloads, 1 in progress, 50%'");
    js(chrome, @"$('downloads').click();0");
    check(chrome, @"downloads.on && floeCurve.resting && document.querySelectorAll('.dl').length===7");
    expect(@"words", [js(chrome, @"document.querySelector('.dl .much').textContent") isEqual:@"0.5 of 1 MB"]);
    js(chrome, @"document.querySelector('.dl [data-act=cancel]').click();0");
    newest(chrome, @"slow.bin", @"canceled");
    until(@"no partial file", ^BOOL { return onDisk().count == 6; });
    get(page, @"slow");
    half(chrome);
    gate(@"open");
    newest(chrome, @"slow.bin", @"completed");
    expect(@"size", [NSData dataWithContentsOfFile:at(@"slow.bin")].length == 1048576);
    gate(@"shut");
    get(page, @"endless");
    check(chrome, @"$('downloads').matches('.busy.blind')");
    gate(@"open");
    newest(chrome, @"endless.bin", @"completed");
    get(page, @"broken");
    newest(chrome, @"broken.bin", @"failed");
    expect(@"no broken file", ![onDisk() containsObject:@"broken.bin"]);
    printf("PASS progress, cancel, completion, unknown length, broken connection\n");

    // The view that asked goes away. The file still arrives.
    gate(@"shut");
    long tab = [js(chrome, @"state.active") longValue];
    get(page, @"slow");
    half(chrome);
    js(chrome, format(@"send('new');send({close:%ld});0", tab));
    check(chrome, @"state.tabs.length===1 && active().url==='about:blank'");
    page = nil;
    usleep(600000);
    half(chrome);
    gate(@"open");
    newest(chrome, @"slow (1).bin", @"completed");
    page = visit(chrome);
    get(page, @"tab");
    newest(chrome, @"tab.zip", @"completed");
    check(chrome, @"state.tabs.length===1 && active().title==='Files'");
    get(page, @"popup");
    newest(chrome, @"floe-popup.zip", @"completed");
    until(@"no popup is left", ^BOOL { return popupWindow() == nil; });
    printf("PASS closed tab keeps its download, new tab and popup leave nothing behind\n");

    js(chrome, @"downloads.on||openDownloads();0");
    check(chrome, @"downloads.on && floeCurve.resting");
    expect(@"Finder", [js(chrome, @"document.querySelector('.dl [data-act=show]').title") isEqual:@"Show in Finder"]);
    js(chrome, @"document.querySelector('.dl [data-act=open]').click();document.querySelector('.dl [data-act=show]').click();0");
    until(@"open and show", ^BOOL { return opened && shown; });
    NSString *real = at(@"floe-popup.zip").stringByResolvingSymlinksInPath;
    expect(@"the right file", [opened.path.stringByResolvingSymlinksInPath isEqual:real]
        && shown.count == 1 && [shown[0].path.stringByResolvingSymlinksInPath isEqual:real]);
    [NSFileManager.defaultManager removeItemAtPath:at(@"floe-popup.zip") error:nil];
    js(chrome, @"document.querySelector('.dl [data-act=open]').click();0");
    check(chrome, @"document.querySelector('.dl').dataset.state==='gone'");
    js(chrome, @"document.querySelector('#files header button').click();0");
    check(chrome, @"downloads.list.length===0");
    expect(@"files stay", [onDisk() containsObject:@"report.pdf"]);
    printf("PASS open, show in Finder, missing file, clear completed\n");

    gate(@"shut");
    get(page, @"attached");
    newest(chrome, @"report (2).pdf", @"completed");
    get(page, @"slow");
    half(chrome);
    fflush(stdout);
    js(chrome, @"send('closeWindow');0");
}
static void second(WKWebView *chrome) {
    check(chrome, @"downloads.list?.length===2");
    NSString *list = js(chrome, @"downloads.list.map(d=>d.name+' '+d.state).join()");
    expect(list, [list isEqual:@"slow (2).bin failed,report (2).pdf completed"]);
    expect(@"no unfinished file", ![onDisk() containsObject:@"slow (2).bin"]);
    printf("PASS history after a restart, unfinished file removed\n");
    fflush(stdout);
    _exit(0);
}

__attribute__((constructor)) static void begin(void) {
    NSDictionary *env = NSProcessInfo.processInfo.environment;
    if (!(port = env[@"FLOE_PORT"])) return;
    folder = [env[@"HOME"] stringByAppendingPathComponent:@"Downloads"];
    method_setImplementation(class_getInstanceMethod(NSWorkspace.class, @selector(openURL:)), (IMP)openURL);
    method_setImplementation(class_getInstanceMethod(NSWorkspace.class, @selector(activateFileViewerSelectingURLs:)), (IMP)showURLs);
    BOOL again = [env[@"FLOE_AGAIN"] boolValue];
    whenReady(^(WKWebView *chrome) { again ? second(chrome) : first(chrome); });
}
