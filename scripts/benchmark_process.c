#define _DEFAULT_SOURCE
#include <errno.h>
#include <stdio.h>
#include <sys/resource.h>
#include <sys/wait.h>
#include <time.h>
#include <unistd.h>

static int report_error(const char *operation)
{
    perror(operation);
    return 125;
}

int main(int argc, char **argv)
{
    if (argc < 3) {
        fputs("uso: benchmark_process medicao executavel [argumentos]\n", stderr);
        return 2;
    }

    struct timespec started, finished;
    if (clock_gettime(CLOCK_MONOTONIC, &started) < 0)
        return report_error("clock_gettime");

    /* O filho herda este processo pequeno antes do exec, em vez do Python. */
    pid_t child = fork();
    if (child < 0)
        return report_error("fork");
    if (child == 0) {
        execv(argv[2], argv + 2);
        perror("execv");
        _exit(127);
    }

    int status;
    struct rusage usage;
    pid_t waited;
    do {
        waited = wait4(child, &status, 0, &usage);
    } while (waited < 0 && errno == EINTR);
    if (waited < 0)
        return report_error("wait4");
    if (clock_gettime(CLOCK_MONOTONIC, &finished) < 0)
        return report_error("clock_gettime");

    if (WIFSIGNALED(status))
        return 128 + WTERMSIG(status);
    if (!WIFEXITED(status))
        return 125;

    const double elapsed_ms = 1000.0 * (finished.tv_sec - started.tv_sec)
        + (finished.tv_nsec - started.tv_nsec) / 1000000.0;
    const double cpu_ms = 1000.0 * (usage.ru_utime.tv_sec + usage.ru_stime.tv_sec)
        + (usage.ru_utime.tv_usec + usage.ru_stime.tv_usec) / 1000.0;
    FILE *metrics = fopen(argv[1], "w");
    if (metrics == NULL)
        return report_error("fopen");
    const int written = fprintf(metrics, "%.3f %.3f %ld\n", elapsed_ms, cpu_ms, usage.ru_maxrss);
    if (fclose(metrics) < 0 || written < 0)
        return report_error("escrever medição");

    return WEXITSTATUS(status);
}
