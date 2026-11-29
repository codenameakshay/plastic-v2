#include <errno.h>
#include <spawn.h>
#include <stdio.h>
#include <stdlib.h>
#include <string.h>

static int record_reveal(pid_t *pid, const char *path,
                         const posix_spawn_file_actions_t *actions,
                         const posix_spawnattr_t *attrs, char *const argv[],
                         char *const env[]) {
    const char *witness = getenv("PLASTIC_GUI_REVEAL_REQUEST");
    if (!witness || strcmp(path, "/usr/bin/open") != 0)
        return EPERM;
    FILE *out = fopen(witness, "wx");
    if (!out)
        return errno;
    const int path_written = fprintf(out, "%s\n", path);
    int written = path_written;
    for (size_t i = 0; argv[i] && written >= 0; ++i)
        written = fprintf(out, "%s\n", argv[i]);
    if (fclose(out) != 0 || path_written < 0 || written < 0)
        return EIO;
    char *const replacement[] = {"/usr/bin/true", NULL};
    return posix_spawn(pid, replacement[0], actions, attrs, replacement, env);
}

__attribute__((used, section("__DATA,__interpose")))
static const struct {
    const void *replacement;
    const void *original;
} reveal = { (const void *)record_reveal, (const void *)posix_spawn };
