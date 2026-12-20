// Keeping downloads out of the device backup.
//
// The radio station packs are downloads the game can fetch again, up to a
// few hundred megabytes, and they live under Library/Application Support,
// which iOS backs up with the app. Marking the packs folder excluded keeps
// them out of iCloud and computer backups; the system still never deletes
// them, unlike Library/Caches. Called each time a download starts, since a
// restore or a folder made again would lose the mark.

#import <Foundation/Foundation.h>

// 1 when `path` (a UTF-8 folder path) is now excluded from backup, else 0.
int32_t ff_exclude_from_backup(const char *path) {
    if (path == NULL) {
        return 0;
    }
    @autoreleasepool {
        NSString *folder = [NSString stringWithUTF8String:path];
        if (folder == nil) {
            return 0;
        }
        NSURL *url = [NSURL fileURLWithPath:folder isDirectory:YES];
        NSError *error = nil;
        BOOL done = [url setResourceValue:@YES
                                   forKey:NSURLIsExcludedFromBackupKey
                                    error:&error];
        return done ? 1 : 0;
    }
}
