/* Reports the main thread's stack base and size as seen through
 * pthread_getattr_np + pthread_attr_getstack. Rust std's Linux stack-overflow
 * guard computes (stack base - page size), so a bogus base breaks startup. */
#define _GNU_SOURCE 1
#include <pthread.h>
#include <stdio.h>
#include <sys/resource.h>

int main(void)
{
    pthread_attr_t attr;
    void *addr = NULL;
    size_t size = 0;
    int local = 0;
    struct rlimit rl;
    int e1 = pthread_getattr_np(pthread_self(), &attr);
    int e2 = pthread_attr_getstack(&attr, &addr, &size);
    getrlimit(RLIMIT_STACK, &rl);
    printf("getattr_np=%d getstack=%d base=%p size=%zu local=%p rlimit_cur=%lu\n",
           e1, e2, addr, size, (void *)&local, (unsigned long)rl.rlim_cur);
    return 0;
}
