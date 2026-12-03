/*
 * Prints ABI-relevant sizes and offsets. Build twice and diff:
 *   scripts/relibc-cc.sh probes/layout-check.c out/layout-relibc
 *   gcc -D_GNU_SOURCE probes/layout-check.c -o out/layout-glibc
 */
#define _GNU_SOURCE 1
#include <stddef.h>
#include <stdio.h>
#include <sys/stat.h>
#include <sys/types.h>
#include <link.h>

#define SHOW_OFF(T, f) printf("offsetof(" #T ", " #f ")=%zu\n", offsetof(T, f))
#define SHOW_SIZE(T) printf("sizeof(" #T ")=%zu\n", sizeof(T))

int main(void)
{
    SHOW_SIZE(off_t);
    SHOW_SIZE(ino_t);
    SHOW_SIZE(mode_t);
    SHOW_SIZE(struct stat);
    SHOW_OFF(struct stat, st_dev);
    SHOW_OFF(struct stat, st_ino);
    SHOW_OFF(struct stat, st_mode);
    SHOW_OFF(struct stat, st_nlink);
    SHOW_OFF(struct stat, st_uid);
    SHOW_OFF(struct stat, st_size);
    SHOW_OFF(struct stat, st_blksize);
    SHOW_OFF(struct stat, st_blocks);
    SHOW_OFF(struct stat, st_mtim);
    SHOW_SIZE(struct dl_phdr_info);
    SHOW_SIZE(ElfW(Phdr));
    return 0;
}
