/* glibc ground truth: how inet_aton and getaddrinfo(AI_NUMERICHOST) resolve a
 * string — i.e. what connect() will actually dial. Reads one string per line
 * from argv-less stdin as a JSON array via a tiny hand parse is overkill; instead
 * we read NUL-separated strings on stdin and print "inet_aton_ip\tgai_ip" per line. */
#include <stdio.h>
#include <string.h>
#include <arpa/inet.h>
#include <netdb.h>
#include <stdlib.h>

int main(void) {
    char buf[4096];
    size_t n = fread(buf, 1, sizeof(buf) - 1, stdin);
    buf[n] = 0;
    /* strings are NUL-separated; iterate */
    size_t i = 0;
    while (i < n) {
        char *s = buf + i;
        size_t len = strlen(s);
        /* inet_aton */
        struct in_addr a;
        char ia[64] = "ERR";
        if (inet_aton(s, &a)) {
            unsigned long v = ntohl(a.s_addr);
            snprintf(ia, sizeof(ia), "%lu.%lu.%lu.%lu",
                     (v >> 24) & 255, (v >> 16) & 255, (v >> 8) & 255, v & 255);
        }
        /* getaddrinfo numeric host */
        char ga[128] = "ERR";
        struct addrinfo hints, *res = NULL;
        memset(&hints, 0, sizeof(hints));
        hints.ai_family = AF_INET;
        hints.ai_flags = AI_NUMERICHOST;
        if (getaddrinfo(s, NULL, &hints, &res) == 0 && res) {
            struct sockaddr_in *si = (struct sockaddr_in *)res->ai_addr;
            inet_ntop(AF_INET, &si->sin_addr, ga, sizeof(ga));
            freeaddrinfo(res);
        }
        printf("%s\t%s\n", ia, ga);
        i += len + 1;
    }
    return 0;
}
