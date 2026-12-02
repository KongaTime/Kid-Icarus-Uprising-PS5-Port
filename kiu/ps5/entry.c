#include <dirent.h>
#include <errno.h>
#include <pthread.h>
#include <stddef.h>
#include <stdint.h>
#include <stdatomic.h>
#include <stdio.h>
#include <string.h>
#include <strings.h>
#include <sys/stat.h>
#include <vulkan/vulkan.h>

extern VKAPI_ATTR PFN_vkVoidFunction VKAPI_CALL
vk_icdGetInstanceProcAddr(VkInstance instance, const char *name);

extern int zakuro_ps5_bringup(const char *rom, const char *data_dir);

PFN_vkGetInstanceProcAddr zakuro_ps5_resolver(void)
{
    return vk_icdGetInstanceProcAddr;
}

/* FreeBSD's Rust std needs ELF module enumeration for symbolized
 * backtraces. The PS5 SDK has no such interface. Report no modules.
 */
struct dl_phdr_info;
int dl_iterate_phdr(int (*callback)(struct dl_phdr_info *, size_t, void *),
                    void *data)
{
    (void)callback;
    (void)data;
    return 0;
}

/* Thread names are optional and FreeBSD's entry point is unavailable. */
__attribute__((visibility("hidden")))
int pthread_setname_np(pthread_t thread, const char *name)
{
    (void)thread;
    (void)name;
    return ENOSYS;
}

/* Rust's FreeBSD target and the PS5 SDK disagree on struct stat layout.
 * Only transfer fixed-width fields across the interface. */
int zakuro_ps5_path_info(const char *path, uint64_t *size)
{
    struct stat info;
    if (stat(path, &info) != 0)
        return 0;
    *size = info.st_size < 0 ? 0 : (uint64_t)info.st_size;
    if (S_ISREG(info.st_mode))
        return 1;
    if (S_ISDIR(info.st_mode))
        return 2;
    return 3;
}

int sceUserServiceInitialize(const void *parameters);
int sceUserServiceGetInitialUser(int32_t *user);
int scePadInit(void);
int scePadOpen(int32_t user, int32_t type, int32_t index, const void *parameters);
int scePadGetHandle(int32_t user, int32_t type, int32_t index);
int scePadRead(int32_t handle, void *samples, int32_t capacity);
int scePadClose(int32_t handle);
int scePadSetMotionSensorState(int32_t handle, _Bool enable);

/* Sample offsets match the console ABI used in the PS5 ReXGlue Template. */
struct pad_sample {
    uint32_t buttons;
    uint8_t lx, ly, rx, ry, l2, r2;
    uint8_t padding[2];
    float orientation[4];
    float acceleration[3];
    float angular_velocity[3];
    uint8_t touch[24];
    int32_t connected;
    uint8_t trailing[40];
};
_Static_assert(sizeof(struct pad_sample) == 120, "pad sample size");
_Static_assert(offsetof(struct pad_sample, connected) == 0x4c, "pad connected offset");
_Static_assert(offsetof(struct pad_sample, angular_velocity) == 0x28, "pad gyroscope offset");

struct zakuro_pad {
    uint32_t buttons;
    uint8_t lx, ly, rx, ry, l2, r2;
    float gyro[3];
    uint16_t touch_x, touch_y;
    uint8_t touches;
};

int32_t zakuro_ps5_pad_open(void)
{
    int32_t user;
    (void)sceUserServiceInitialize(NULL);
    if (sceUserServiceGetInitialUser(&user) < 0 || scePadInit() < 0)
        return -1;
    int32_t handle = scePadOpen(user, 0, 0, NULL);
    if (handle < 0)
        handle = scePadGetHandle(user, 0, 0);
    if (handle >= 0)
        (void)scePadSetMotionSensorState(handle, 1);
    return handle;
}

void zakuro_ps5_pad_poll(int32_t handle, struct zakuro_pad *input)
{
    struct pad_sample samples[8];
    int count = scePadRead(handle, samples, 8);
    if (count > 0 && count <= 8) {
        const struct pad_sample *sample = &samples[count - 1];
        if (sample->connected && !(sample->buttons & 0x80000000u)) {
            *input = (struct zakuro_pad) {
                sample->buttons, sample->lx, sample->ly, sample->rx, sample->ry,
                sample->l2, sample->r2,
                {sample->angular_velocity[0], sample->angular_velocity[1],
                 sample->angular_velocity[2]},
                /* ScePadTouchData: the count, then each touch's x and y */
                (uint16_t)(sample->touch[8] | sample->touch[9] << 8),
                (uint16_t)(sample->touch[10] | sample->touch[11] << 8),
                sample->touch[0]
            };
            return;
        }
    } else if (count == 0) {
        return;
    }
    *input = (struct zakuro_pad) {0, 128, 128, 128, 128, 0, 0, {0, 0, 0}, 0, 0, 0};
}

void zakuro_ps5_pad_close(int32_t handle)
{
    (void)scePadClose(handle);
}

int sceSystemServiceHideSplashScreen(void);
int sceSystemServiceLoadExec(const char *path, const char *const *argv);
int sceKernelUsleep(unsigned int microseconds);

int sceAudioOutInit(void);
int sceAudioOutOpen(int user, int type, int index, unsigned length,
                    unsigned sample_rate, unsigned format);
int sceAudioOutOutput(int port, const void *samples);
int sceAudioOutClose(int port);

/* About 60 ms is queued before output starts and again after an underrun, so a
   short guest stall becomes one brief gap instead of a run of partial blocks. */
enum { GRAIN_FRAMES = 256, QUEUE_FRAMES = 12288, PRIME_FRAMES = 2880 };
struct stereo_sample { int16_t left, right; };
static struct stereo_sample audio_queue[QUEUE_FRAMES];
static unsigned audio_head, audio_count;
static pthread_mutex_t audio_lock = PTHREAD_MUTEX_INITIALIZER;
static pthread_t audio_thread;
static atomic_bool audio_running;
static int audio_port = -1;
static int audio_primed;
static unsigned audio_underruns;

static void *audio_worker(void *unused)
{
    (void)unused;
    _Alignas(64) struct stereo_sample grain[GRAIN_FRAMES];
    while (atomic_load(&audio_running)) {
        memset(grain, 0, sizeof(grain));
        pthread_mutex_lock(&audio_lock);
        if (!audio_primed && audio_count >= PRIME_FRAMES)
            audio_primed = 1;
        else if (audio_primed && audio_count < GRAIN_FRAMES) {
            audio_primed = 0;
            audio_underruns++;
        }
        unsigned take = !audio_primed ? 0
            : audio_count < GRAIN_FRAMES ? audio_count : GRAIN_FRAMES;
        for (unsigned i = 0; i < take; i++) {
            grain[i] = audio_queue[audio_head];
            audio_head = (audio_head + 1) % QUEUE_FRAMES;
        }
        audio_count -= take;
        pthread_mutex_unlock(&audio_lock);
        if (sceAudioOutOutput(audio_port, grain) < 0)
            sceKernelUsleep(5000);
    }
    return NULL;
}

int zakuro_ps5_audio_start(void)
{
    int status = sceAudioOutInit();
    if (status < 0 && (uint32_t)status != 0x8026000eu)
        return status;
    audio_port = sceAudioOutOpen(0xff, 0, 0, GRAIN_FRAMES, 48000, 1);
    if (audio_port < 0)
        return audio_port;
    audio_head = audio_count = 0;
    audio_primed = 0;
    audio_underruns = 0;
    atomic_store(&audio_running, 1);
    status = pthread_create(&audio_thread, NULL, audio_worker, NULL);
    if (status != 0) {
        atomic_store(&audio_running, 0);
        sceAudioOutClose(audio_port);
        audio_port = -1;
        return -status;
    }
    return 0;
}

void zakuro_ps5_audio_push(const struct stereo_sample *samples, size_t count)
{
    if (count > QUEUE_FRAMES) {
        samples += count - QUEUE_FRAMES;
        count = QUEUE_FRAMES;
    }
    pthread_mutex_lock(&audio_lock);
    if (audio_count + count > QUEUE_FRAMES) {
        unsigned discard = audio_count + (unsigned)count - QUEUE_FRAMES;
        audio_head = (audio_head + discard) % QUEUE_FRAMES;
        audio_count -= discard;
    }
    unsigned tail = (audio_head + audio_count) % QUEUE_FRAMES;
    for (size_t i = 0; i < count; i++) {
        audio_queue[tail] = samples[i];
        tail = (tail + 1) % QUEUE_FRAMES;
    }
    audio_count += (unsigned)count;
    pthread_mutex_unlock(&audio_lock);
}

unsigned zakuro_ps5_audio_queued(void)
{
    pthread_mutex_lock(&audio_lock);
    unsigned queued = audio_count;
    pthread_mutex_unlock(&audio_lock);
    return queued;
}

/* Frames queued now, and underruns since the last call. */
unsigned zakuro_ps5_audio_status(unsigned *underruns)
{
    pthread_mutex_lock(&audio_lock);
    unsigned queued = audio_count;
    *underruns = audio_underruns;
    audio_underruns = 0;
    pthread_mutex_unlock(&audio_lock);
    return queued;
}

void zakuro_ps5_audio_stop(void)
{
    atomic_store(&audio_running, 0);
    pthread_join(audio_thread, NULL);
    sceAudioOutClose(audio_port);
    audio_port = -1;
}

void zakuro_ps5_log(const char *message)
{
    FILE *results = fopen("/app0/zakuro-ps5-results.txt", "a");
    if (results != NULL) {
        fprintf(results, "%s\n", message);
        fclose(results);
    }
}

void catchReturnFromMain(int status)
{
    char message[64];
    snprintf(message, sizeof(message), "Returned %d", status);
    zakuro_ps5_log(message);
    (void)sceSystemServiceLoadExec("exit", NULL);
    for (;;)
        sceKernelUsleep(100000);
}

static int find_rom(char *path, size_t capacity)
{
    DIR *folder = opendir("/app0");
    if (folder == NULL) {
        zakuro_ps5_log("Cannot read the app folder");
        return 1;
    }
    int found = 0;
    struct dirent *entry;
    while ((entry = readdir(folder)) != NULL) {
        const char *extension = strrchr(entry->d_name, '.');
        if (extension == NULL || strcasecmp(extension, ".3ds") != 0)
            continue;
        if (found) {
            zakuro_ps5_log("Keep only one .3ds file in the app folder");
            closedir(folder);
            return 1;
        }
        int written = snprintf(path, capacity, "/app0/%s", entry->d_name);
        if (written < 0 || (size_t)written >= capacity) {
            zakuro_ps5_log("ROM path is too long");
            closedir(folder);
            return 1;
        }
        found = 1;
    }
    closedir(folder);
    if (!found)
        zakuro_ps5_log("No .3ds found in the app folder");
    return !found;
}

int main(void)
{
    FILE *results = fopen("/app0/zakuro-ps5-results.txt", "w");
    if (results != NULL)
        fclose(results);
    /* The Vulkan driver reports its submission timings on stderr, every ten
       seconds; keep them beside the results. Line buffered, so a crash keeps
       what was written. */
    if (freopen("/app0/zakuro-ps5-stderr.txt", "w", stderr) != NULL)
        setvbuf(stderr, NULL, _IOLBF, 0);
    zakuro_ps5_log("Starting Zakuro PS5 bring-up");
    char rom[1024];
    if (find_rom(rom, sizeof(rom)))
        return 1;
    const char *data_dir = "/app0/zakuro-data";
    if (mkdir(data_dir, 0777) != 0 && errno != EEXIST) {
        zakuro_ps5_log(strerror(errno));
        return 1;
    }
    (void)sceSystemServiceHideSplashScreen();
    return zakuro_ps5_bringup(rom, data_dir);
}
