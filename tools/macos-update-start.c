// The program that a test copy of floe starts with. macOS opens an app without the
// surroundings of whoever asked, so a floe that comes back after an update would find
// the real profile. This one goes in front of it: it takes the folder that the app
// lies in for its home, closes the rest of the Mac's files to writing and the home of
// whoever uses it to reading, and only then becomes floe. Used by tests/update_mac.py.
#include <libgen.h>
#include <mach-o/dyld.h>
#include <pwd.h>
#include <stdio.h>
#include <stdlib.h>
#include <string.h>
#include <unistd.h>

int sandbox_init_with_parameters(const char *profile, unsigned long long flags,
                                 const char *const parameters[], char **error);

static const char RULES[] =
    "(version 1) (allow default)"
    "(deny file-write* (subpath \"/Users\") (subpath \"/Applications\"))"
    "(deny file-read* (subpath (param \"HOME\")))";

int main(void) {
    char own[4096], path[4096], root[4096], floe[4200], probe[4200], home[4200], list[4200], line[4096];
    unsigned size = sizeof own;
    if (_NSGetExecutablePath(own, &size) || !realpath(own, path)) return 1;
    // <root>/Applications/floe.app/Contents/MacOS/start
    strcpy(root, path);
    for (int i = 0; i < 5; i++) strcpy(root, dirname(strcpy(line, root)));
    struct passwd *user = getpwuid(getuid());
    snprintf(list, sizeof list, "%s/surroundings", root);
    FILE *file = fopen(list, "r");
    // Never without the folder of a test around it, and never inside of a real home.
    if (!file || !user || !strncmp(root, "/Users/", 7)) return 1;

    const char *const with[] = {"HOME", user->pw_dir, NULL};
    char *error = NULL;
    if (sandbox_init_with_parameters(RULES, 0, with, &error)) {
        fprintf(stderr, "no sandbox: %s\n", error ? error : "");
        return 1;
    }
    // Closed, as it was told to be.
    if (!access(user->pw_dir, R_OK)) return 1;

    while (fgets(line, sizeof line, file)) {
        line[strcspn(line, "\n")] = 0;
        char *value = strchr(line, '=');
        if (value) *value = 0, setenv(line, value + 1, 1);
    }
    fclose(file);
    snprintf(home, sizeof home, "%s/home", root);
    snprintf(probe, sizeof probe, "%s/probe.dylib", root);
    setenv("HOME", home, 1);
    setenv("CFFIXED_USER_HOME", home, 1);
    setenv("DYLD_INSERT_LIBRARIES", probe, 1);
    snprintf(floe, sizeof floe, "%s/floe", dirname(strcpy(line, path)));
    snprintf(list, sizeof list, "%s/floe.log", root);
    freopen(list, "a", stderr);
    execl(floe, floe, (char *)NULL);
    return 1;
}
