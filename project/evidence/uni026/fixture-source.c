#include <stdio.h>
int main(void) {
    FILE *f = fopen("/tmp/unify-appimage-executed", "w");
    if (f) {
        fputs("executed\n", f);
        fclose(f);
    }
    return 0;
}
