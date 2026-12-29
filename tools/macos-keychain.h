// A Keychain in memory, so a probe never reaches the one of whoever uses this Mac.
#import <Security/Security.h>
#pragma clang diagnostic ignored "-Wdeprecated-declarations"

static NSMutableDictionary<NSString *, NSData *> *vault;
static NSString *entry(UInt32 sn, const char *s, UInt32 an, const char *a) {
    if (!vault) vault = [NSMutableDictionary new];
    return [NSString stringWithFormat:@"%.*s/%.*s", (int)sn, s, (int)an, a];
}
static OSStatus noDomain(SecPreferencesDomain d, SecKeychainRef *k) { *k = (SecKeychainRef)CFStringCreateMutable(NULL, 0); return 0; }
static OSStatus noDefault(SecKeychainRef *k) { return noDomain(0, k); }
static OSStatus findSecret(CFTypeRef in, UInt32 sn, const char *s, UInt32 an, const char *a, UInt32 *n, void **data, SecKeychainItemRef *item) {
    @synchronized(NSProcessInfo.processInfo) {
        NSString *name = entry(sn, s, an, a);
        NSData *held = vault[name];
        if (!held) return errSecItemNotFound;
        if (n) *n = (UInt32)held.length;
        if (data) { *data = malloc(held.length + 1); memcpy(*data, held.bytes, held.length); }
        if (item) *item = (SecKeychainItemRef)CFStringCreateMutableCopy(NULL, 0, (__bridge CFStringRef)name);
        return 0;
    }
}
static OSStatus addSecret(SecKeychainRef in, UInt32 sn, const char *s, UInt32 an, const char *a, UInt32 n, const void *data, SecKeychainItemRef *item) {
    @synchronized(NSProcessInfo.processInfo) {
        NSString *name = entry(sn, s, an, a);
        vault[name] = [NSData dataWithBytes:data length:n];
        if (item) *item = (SecKeychainItemRef)CFStringCreateMutableCopy(NULL, 0, (__bridge CFStringRef)name);
        return 0;
    }
}
static OSStatus setSecret(SecKeychainItemRef item, const SecKeychainAttributeList *l, UInt32 n, const void *data) {
    @synchronized(NSProcessInfo.processInfo) { vault[[(__bridge NSString *)item copy]] = [NSData dataWithBytes:data length:n]; return 0; }
}
static OSStatus dropSecret(SecKeychainItemRef item) {
    @synchronized(NSProcessInfo.processInfo) { [vault removeObjectForKey:(__bridge NSString *)item]; return 0; }
}
static OSStatus freeSecret(SecKeychainAttributeList *l, void *data) { free(data); return 0; }
__attribute__((used, section("__DATA,__interpose"))) static struct { const void *with, *instead; } swaps[] = {
    {noDomain, SecKeychainCopyDomainDefault}, {noDefault, SecKeychainCopyDefault}, {findSecret, SecKeychainFindGenericPassword},
    {addSecret, SecKeychainAddGenericPassword}, {setSecret, SecKeychainItemModifyAttributesAndData},
    {dropSecret, SecKeychainItemDelete}, {freeSecret, SecKeychainItemFreeContent},
};
