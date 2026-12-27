// Linux test instrumentation for the editor process. Interposes libc network
// calls. Direct system calls and statically linked libraries are outside scope.
#define _GNU_SOURCE
#include <arpa/inet.h>
#include <dlfcn.h>
#include <errno.h>
#include <stdlib.h>
#include <stdio.h>
#include <sys/socket.h>

static void record(const char *line) {
    FILE *out = fopen(getenv("SIGIL_NETWORK_RECORD"), "a");
    if (!out) abort();
    fprintf(out, "%s\n", line);
    fclose(out);
}

__attribute__((constructor)) static void startup(void) { record("loaded"); }

static int allowed(const struct sockaddr *addr, socklen_t len) {
    if (!addr) return 1;
    if (addr->sa_family == AF_INET) {
        const struct sockaddr_in *v4 = (const struct sockaddr_in *)addr;
        if (len >= sizeof(*v4) && (ntohl(v4->sin_addr.s_addr) >> 24) == 127) return 1;
    } else if (addr->sa_family == AF_INET6) {
        const struct sockaddr_in6 *v6 = (const struct sockaddr_in6 *)addr;
        if (len >= sizeof(*v6) && IN6_IS_ADDR_LOOPBACK(&v6->sin6_addr)) return 1;
    } else return 1;
    record("non-loopback attempt");
    errno = ENETUNREACH;
    return 0;
}

int connect(int fd, const struct sockaddr *addr, socklen_t len) {
    int (*next)(int, const struct sockaddr *, socklen_t) = dlsym(RTLD_NEXT, "connect");
    return allowed(addr, len) ? next(fd, addr, len) : -1;
}
ssize_t sendto(int fd, const void *buf, size_t n, int flags,
               const struct sockaddr *addr, socklen_t len) {
    ssize_t (*next)(int, const void *, size_t, int, const struct sockaddr *, socklen_t) =
        dlsym(RTLD_NEXT, "sendto");
    return allowed(addr, len) ? next(fd, buf, n, flags, addr, len) : -1;
}
ssize_t sendmsg(int fd, const struct msghdr *msg, int flags) {
    ssize_t (*next)(int, const struct msghdr *, int) = dlsym(RTLD_NEXT, "sendmsg");
    return allowed(msg->msg_name, msg->msg_namelen) ? next(fd, msg, flags) : -1;
}
