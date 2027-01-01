// Run with tools/macos-speed.py. Loaded into floe, it times what somebody waits
// for and prints one line per sample: a name, a tab and a number.
#import <libproc.h>
#import <mach/mach_time.h>
#import "macos-probe.h"

static void note(NSString *name, double value) { printf("%s\t%.3f\n", name.UTF8String, value); fflush(stdout); }

// Runs an async function in the chrome. Its answer is an array of [name, ms].
static void timed(WKWebView *chrome, NSString *body) {
    js(chrome, [NSString stringWithFormat:@"window.took=null;(async()=>{const out=[];%@;return out})()"
        ".then(o=>took=o,e=>took=[['error '+e,0]]);0", body]);
    check(chrome, @"window.took");
    for (NSArray *pair in js(chrome, @"took")) {
        expect(pair[0], ![pair[0] hasPrefix:@"error"]);
        note(pair[0], [pair[1] doubleValue]);
    }
    check(chrome, @"floeCurve.resting");
}
static NSString *address(NSString *path) { return [NSString stringWithFormat:@"http://127.0.0.1:%@/%@", port, path]; }
static void visit(WKWebView *chrome, NSString *path) {
    js(chrome, [NSString stringWithFormat:@"send({go:'%@'});0", address(path)]);
    check(chrome, [NSString stringWithFormat:@"active().url==='%@' && active().title && !active().loading && !active().fresh && floeCurve.resting", address(path)]);
}
static void openTab(WKWebView *chrome, NSString *path) {
    js(chrome, @"send('new');0");
    check(chrome, @"active().url==='about:blank'");
    visit(chrome, path);
}
static void only(WKWebView *chrome, NSString *keep, int count) {
    js(chrome, [NSString stringWithFormat:@"state.tabs.filter(t=>!(%@)).forEach(t=>send({close:t.id}));0", keep]);
    check(chrome, [NSString stringWithFormat:@"state.tabs.length===%d && floeCurve.resting", count]);
}

// The processes of this window: floe itself, its pages, and what draws and loads for them.
static NSSet<NSNumber *> *processes(void) {
    NSMutableSet *all = [NSMutableSet setWithObject:@(getpid())];
    onMain(^{
        NSMutableArray *views = [NSMutableArray new];
        collect(mainWindow.contentView, views);
        for (WKWebView *view in views)
            for (NSString *key in @[@"_webProcessIdentifier", @"_gpuProcessIdentifier"])
                if ([view respondsToSelector:NSSelectorFromString(key)]) {
                    int pid = [[view valueForKey:key] intValue];
                    if (pid > 0) [all addObject:@(pid)];
                }
    });
    return all;
}
static void usage(NSSet<NSNumber *> *pids, double *mib, double *seconds) {
    static mach_timebase_info_data_t base;
    if (!base.denom) mach_timebase_info(&base);
    *mib = *seconds = 0;
    for (NSNumber *pid in pids) {
        struct rusage_info_v4 use;
        if (proc_pid_rusage(pid.intValue, RUSAGE_INFO_V4, (rusage_info_t *)&use)) continue;
        *mib += use.ri_phys_footprint / 1048576.;
        *seconds += (double)(use.ri_user_time + use.ri_system_time) * base.numer / base.denom / 1e9;
    }
}

static void tabs(WKWebView *chrome) {
    visit(chrome, @"a");
    only(chrome, @"t.id===state.active", 1);
    openTab(chrome, @"b");
    // Counts turns of the event loop, not frames, so the display does not round the result.
    js(chrome, @"window.until=async ok=>{const c=new MessageChannel(),turn=()=>new Promise(r=>{c.port1.onmessage=r;c.port2.postMessage(0)}),"
        "end=performance.now()+8000;while(!ok()){if(performance.now()>end)throw Error('late: '+ok);await turn()}};"
        "window.painted=()=>new Promise(r=>requestAnimationFrame(()=>setTimeout(r)));0");
    for (int many = 0; many < 2; many++) {
        NSString *size = many ? @"152 tabs" : @"2 tabs";
        if (many) {
            js(chrome, @"window.pair=state.tabs.map(t=>t.id);for(let i=0;i<150;i++)send('new');0");
            check(chrome, @"state.tabs.length===152 && floeCurve.resting");
            js(chrome, @"send({select:pair[0]});0");
            check(chrome, @"state.active===pair[0] && !active().loading && floeCurve.resting");
        } else js(chrome, @"window.pair=state.tabs.map(t=>t.id);0");
        for (int i = 0; i < 6; i++)
            timed(chrome, [NSString stringWithFormat:@"const from=state.active,t=performance.now();send('new');"
                "await until(()=>state.active!==from&&active().url==='about:blank');out.push(['new tab in the sidebar, %@',performance.now()-t]);"
                "await painted();out.push(['new tab painted, %@',performance.now()-t]);"
                "const made=state.active;send({close:made});await until(()=>state.active!==made);"
                "if(state.active!==from){send({select:from});await until(()=>state.active===from)}", size, size]);
        for (int i = 0; i < 10; i++)
            timed(chrome, [NSString stringWithFormat:@"const to=pair.find(id=>id!==state.active),t=performance.now();send({select:to});"
                "await until(()=>state.active===to);out.push(['switch in the sidebar, %@',performance.now()-t]);"
                "document.body.offsetHeight;out.push(['switch laid out, %@',performance.now()-t]);await painted();out.push(['switch painted, %@',performance.now()-t])", size, size, size]);
        for (int i = 0; i < 4; i++)
            timed(chrome, [NSString stringWithFormat:@"let was,go=true;const f=t=>{if(was)out.push(['sidebar frame, %@',t-was]);was=t;if(go)requestAnimationFrame(f)};"
                "requestAnimationFrame(f);cycleSidebar();await new Promise(r=>setTimeout(r,500));go=false", size]);
    }
}
static void awake(WKWebView *chrome) {
    visit(chrome, @"a");
    only(chrome, @"t.id===state.active", 1);
    for (NSString *path in @[@"b", @"c", @"d", @"e", @"f", @"g"]) openTab(chrome, path);
    js(chrome, @"window.woke=null;for(const name of ['render','pageChanged']){const was=window[name];window[name]=(...a)=>{const r=was(...a),w=window.woke;"
        "if(w&&state.active===w.id){const t=performance.now()-w.from;w.listed??=t;if(!active().loading)w.came??=t}return r}}0");
    for (int i = 0; i < 12; i++) {
        check(chrome, @"floeCurve.resting && state.tabs.some(t=>t.asleep)");
        js(chrome, @"{const id=state.tabs.find(t=>t.asleep).id;window.woke={id,from:performance.now()};send({select:id})}0");
        usleep(300000);
        check(chrome, @"woke.came!==undefined");
        note(@"wake a sleeping tab, sidebar", [js(chrome, @"woke.listed") doubleValue]);
        note(@"wake a sleeping tab, page loaded", [js(chrome, @"woke.came") doubleValue]);
        check(chrome, @"!active().fresh");
    }
}
static void load(WKWebView *chrome) {
    visit(chrome, @"a");
    for (int i = 0; i < 9; i++) {
        NSString *path = [NSString stringWithFormat:@"heavy-%d", i];
        visit(chrome, path);
        WKWebView *page = find(mainWindow, ^BOOL(WKWebView *v) { return [v.URL.absoluteString isEqual:address(path)]; });
        check(page, @"performance.getEntriesByType('navigation')[0].loadEventEnd>0");
        if (i) note(@"load, 120 scripts", [js(page, @"performance.getEntriesByType('navigation')[0].loadEventEnd") doubleValue]);
    }
}
static void idle(WKWebView *chrome) {
    double mib, before, after;
    visit(chrome, @"a");
    only(chrome, @"t.id===state.active", 1);
    sleep(4);
    NSSet *pids = processes();
    usage(pids, &mib, &before);
    note(@"memory, 1 page (MiB)", mib);
    sleep(10);
    usage(pids, &mib, &after);
    note(@"idle CPU (% of a core)", (after - before) * 10);
    openTab(chrome, @"b");
    openTab(chrome, @"c");
    sleep(3);
    usage(processes(), &mib, &after);
    note(@"memory, 3 pages (MiB)", mib);
}

__attribute__((constructor)) static void start(void) {
    NSString *part = NSProcessInfo.processInfo.environment[@"FLOE_SPEED"];
    port = NSProcessInfo.processInfo.environment[@"FLOE_PORT"];
    unsetenv("DYLD_INSERT_LIBRARIES");
    whenReady(^(WKWebView *chrome) {
        if ([part isEqual:@"startup"]) usleep(400000);
        if ([part isEqual:@"tabs"]) tabs(chrome);
        if ([part isEqual:@"awake"]) awake(chrome);
        if ([part isEqual:@"load"]) load(chrome);
        if ([part isEqual:@"idle"]) idle(chrome);
        printf("done\t0\n");
        fflush(stdout);
        onMain(^{ [NSApp terminate:nil]; });
        sleep(5);
        _exit(0);
    });
}
