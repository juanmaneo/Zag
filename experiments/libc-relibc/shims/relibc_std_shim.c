/*
 * Measurement shim for linking Rust std against Relibc (experiment only).
 *
 * Rust std on glibc-compatible Linux calls the LFS names (open64, stat64, ...)
 * and __xpg_strerror_r. Relibc exports the plain names but not these. Each
 * wrapper forwards to the plain function. On x86_64, glibc uses the same
 * layouts for the 32-bit-off_t and 64-bit-off_t names, so forwarding is only
 * ABI-correct if Relibc's struct stat and off_t match glibc's; that is checked
 * separately in probes/layout-check.c.
 */
#define _GNU_SOURCE 1
#include <elf.h>
#include <errno.h>
#include <fcntl.h>
#include <link.h>
#include <pthread.h>
#include <stdarg.h>
#include <stdint.h>
#include <stdio.h>
#include <string.h>
#include <sys/mman.h>
#include <sys/resource.h>
#include <sys/stat.h>
#include <unistd.h>

int open64(const char *path, int flags, ...)
{
    mode_t mode = 0;
    if (flags & O_CREAT) {
        va_list ap;
        va_start(ap, flags);
        mode = (mode_t)va_arg(ap, int);
        va_end(ap);
    }
    return open(path, flags, mode);
}

int fstat64(int fd, struct stat *buf)
{
    return fstat(fd, buf);
}

int stat64(const char *path, struct stat *buf)
{
    return stat(path, buf);
}

off_t lseek64(int fd, off_t offset, int whence)
{
    return lseek(fd, offset, whence);
}

void *mmap64(void *addr, size_t len, int prot, int flags, int fd, off_t off)
{
    return mmap(addr, len, prot, flags, fd, off);
}

int __xpg_strerror_r(int errnum, char *buf, size_t buflen)
{
    return strerror_r(errnum, buf, buflen);
}

/*
 * Linked with -Wl,--wrap=pthread_getattr_np. Relibc leaves the main thread's
 * stack base and size at NULL and 0 on Linux (src/pthread/mod.rs TODO), which
 * breaks Rust std's stack-guard setup. This fills them in from /proc/self/maps
 * ([stack] end) and RLIMIT_STACK. Approximation of glibc, not a Relibc fix.
 */
int __real_pthread_getattr_np(pthread_t thread, pthread_attr_t *attr);

int __wrap_pthread_getattr_np(pthread_t thread, pthread_attr_t *attr)
{
    void *base = NULL;
    size_t size = 0;
    int rc = __real_pthread_getattr_np(thread, attr);
    if (rc != 0 || pthread_attr_getstack(attr, &base, &size) != 0 || base != NULL) {
        return rc;
    }

    unsigned long top = 0;
    char line[512];
    FILE *maps = fopen("/proc/self/maps", "r");
    if (maps == NULL) {
        return ESRCH;
    }
    while (fgets(line, sizeof line, maps) != NULL) {
        unsigned long lo, hi;
        if (strstr(line, "[stack]") != NULL && sscanf(line, "%lx-%lx", &lo, &hi) == 2) {
            top = hi;
            break;
        }
    }
    fclose(maps);

    struct rlimit rl;
    if (top == 0 || getrlimit(RLIMIT_STACK, &rl) != 0) {
        return ESRCH;
    }
    size = rl.rlim_cur;
    return pthread_attr_setstack(attr, (void *)(top - size), size);
}

/*
 * Relibc has no pthread_setname_np, and Rust std calls it for thread::Builder::name
 * on Linux. Measurement-only no-op: the OS thread name is not set.
 */
int pthread_setname_np(pthread_t thread, const char *name)
{
    (void)thread;
    (void)name;
    return 0;
}

/*
 * glibc >= 2.35 API that the host libgcc_eh unwinder calls (x86_64 layout of
 * glibc's struct dl_find_object: DLFO_STRUCT_HAS_EH_DBASE=0, EH_COUNT=0). Built
 * on Relibc's dl_iterate_phdr. A stub returning -1 made libgcc give up without
 * calling dl_iterate_phdr (observed with gdb; see README).
 */
struct zag_dl_find_object {
    unsigned long long flags;
    void *map_start;
    void *map_end;
    void *link_map;
    void *eh_frame;
    void *sframe;
    unsigned long long reserved[6];
};

struct zag_dlfo_search {
    uintptr_t pc;
    struct zag_dl_find_object *out;
};

static int zag_dlfo_cb(struct dl_phdr_info *info, size_t size, void *data)
{
    struct zag_dlfo_search *s = data;
    uintptr_t lo = UINTPTR_MAX, hi = 0;
    const void *eh = NULL;
    (void)size;
    for (int i = 0; i < info->dlpi_phnum; i++) {
        const Elf64_Phdr *ph = &info->dlpi_phdr[i];
        if (ph->p_type == PT_LOAD) {
            uintptr_t start = info->dlpi_addr + ph->p_vaddr;
            uintptr_t end = start + ph->p_memsz;
            if (start < lo) lo = start;
            if (end > hi) hi = end;
        } else if (ph->p_type == PT_GNU_EH_FRAME) {
            eh = (const void *)(info->dlpi_addr + ph->p_vaddr);
        }
    }
    if (hi == 0 || s->pc < lo || s->pc >= hi) {
        return 0;
    }
    s->out->flags = 0;
    s->out->map_start = (void *)lo;
    s->out->map_end = (void *)hi;
    s->out->link_map = NULL;
    s->out->eh_frame = (void *)eh;
    s->out->sframe = NULL;
    return 1;
}

int _dl_find_object(void *pc, struct zag_dl_find_object *result)
{
    struct zag_dlfo_search s = { (uintptr_t)pc, result };
    return dl_iterate_phdr(zag_dlfo_cb, &s) == 1 ? 0 : -1;
}
