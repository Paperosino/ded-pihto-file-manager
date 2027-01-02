// A cancellable libmtp session. Object IDs stay inside this process.
// MTP2: magic, move support, directory records (parent slot, name), zero, then
// file records (parent slot, name, size), zero. Root is slot zero.
// Request by list index. Stream length-prefixed blocks terminated by zero.
#define _GNU_SOURCE
#include <libmtp.h>
#include <time.h>
#include <endian.h>
#include <stdint.h>
#include <stdlib.h>
#include <stdio.h>
#include <unistd.h>
#include <string.h>
#include <sys/prctl.h>
#include <signal.h>
#include <poll.h>
#include <sys/time.h>

// The list is a cache of session-scoped object IDs. Invalidate the whole
// generation instead of guessing which IDs a store change has recycled.
static int invalidated;
static void event_received(int status, LIBMTP_event_t event, uint32_t id, void *ctx) {
    (void)status; (void)event; (void)id; (void)ctx;
    invalidated = 1;
}

static int input_ready(int watching) {
    if (!watching) return 1;
    struct pollfd input = { .fd = STDIN_FILENO, .events = POLLIN };
    while (!invalidated) {
        int result = poll(&input, 1, 150);
        struct timeval timeout = { .tv_sec = 0, .tv_usec = 1000 };
        if (LIBMTP_Handle_Events_Timeout_Completed(&timeout, &invalidated) < 0)
            return 0;
        if (result < 0) return 0;
        if (result > 0) return !invalidated;
    }
    return 0;
}

static FILE *wire;
static int send_length(uint32_t value) {
    value = htole32(value);
    return fwrite(&value, sizeof value, 1, wire) == 1;
}
// One helper per device, one transfer at a time. Coalesce small USB callbacks
// into bounded frames. Never emit the tail after an unsuccessful transfer.
static unsigned char frame[1024 * 1024];
static uint32_t used;
static int flush_frame(void) {
    if (!used) return 1;
    if (!send_length(used) || fwrite(frame, 1, used, wire) != used || fflush(wire))
        return 0;
    used = 0;
    return 1;
}
static uint16_t put(void *params, void *private_data, uint32_t n, unsigned char *bytes, uint32_t *putlen) {
    (void)params; (void)private_data;
    *putlen = 0;
    while (n) {
        uint32_t space = (uint32_t)sizeof frame - used;
        uint32_t part = n > space ? space : n;
        memcpy(frame + used, bytes, part);
        used += part;
        if (used == sizeof frame && !flush_frame())
            return LIBMTP_HANDLER_RETURN_ERROR;
        *putlen += part;
        n -= part;
        bytes += part;
    }
    return LIBMTP_HANDLER_RETURN_OK;
}
struct folder_slot { uint32_t id, slot; };
static struct folder_slot folders[10000];
static size_t folder_count;

static int compare_id(const void *a, const void *b) {
    uint32_t x = ((const struct folder_slot *)a)->id;
    uint32_t y = ((const struct folder_slot *)b)->id;
    return (x > y) - (x < y);
}

static int write_tree(LIBMTP_folder_t *node, uint32_t parent, unsigned depth) {
    for (; node; node = node->sibling) {
        if (depth > 128 || folder_count >= 10000 || !node->name) return 0;
        size_t n = strlen(node->name);
        if (!n || n > 4096 || !send_length((uint32_t)n) || !send_length(parent) ||
            fwrite(node->name, 1, n, wire) != n) return 0;
        uint32_t slot = (uint32_t)folder_count + 1;
        folders[folder_count++] = (struct folder_slot){node->folder_id, slot};
        if (!write_tree(node->child, slot, depth + 1)) return 0;
    }
    return 1;
}

// Export only into a fresh, randomly named folder on one writable store.
// No delete or overwrite request, including on an interrupted stream.
static uint16_t supply(void *params, void *ctx, uint32_t wanted, unsigned char *data, uint32_t *got) {
    (void)params;
    uint64_t *left = ctx;
    if (*left < wanted) wanted = (uint32_t)*left;
    *got = fread(data, 1, wanted, stdin);
    *left -= *got;
    return *got == wanted ? LIBMTP_HANDLER_RETURN_OK : LIBMTP_HANDLER_RETURN_ERROR;
}

static int read_name(char name[256]) {
    uint32_t n;
    if (fread(&n, sizeof n, 1, stdin) != 1) return 0;
    n = le32toh(n);
    if (!n || n > 255 || fread(name, 1, n, stdin) != n) return 0;
    name[n] = 0;
    return strlen(name) == n && !strpbrk(name, "/\\") && strcmp(name, ".") && strcmp(name, "..");
}

static int export_batch(LIBMTP_mtpdevice_t *dev) {
    if (LIBMTP_Get_Storage(dev, LIBMTP_STORAGE_SORTBY_NOTSORTED) < 0 ||
        !dev->storage || dev->storage->next || dev->storage->AccessCapability != 0) return 12;
    char name[256];
    uint32_t count;
    if (!read_name(name) || strncmp(name,"HICS-",5) || fread(&count,4,1,stdin)!=1) return 12;
    count=le32toh(count);
    if (!count || count > 1000) return 12;
    const uint32_t store = dev->storage->id;
    uint32_t *root_entries = NULL;
    int roots = LIBMTP_Get_Children(dev, store, LIBMTP_FILES_AND_FOLDERS_ROOT, &root_entries);
    free(root_entries);
    if (roots < 0) return 13;
    uint32_t folder = LIBMTP_Create_Folder(dev, name, 0, store);
    if (!folder || !send_length(0) || fflush(wire)) return 13;
    uint32_t *children = NULL;
    int entries = LIBMTP_Get_Children(dev, store, folder, &children);
    free(children);
    if (entries != 0) return 13;
    for (uint32_t i=1; i<=count; ++i) {
        uint64_t size;
        if (!read_name(name) || fread(&size,8,1,stdin)!=1) return 13;
        uint64_t left = le64toh(size);
        LIBMTP_file_t *file = LIBMTP_new_file_t();
        if (!file) return 13;
        file->filename=strdup(name);
        file->filesize=left;
        file->parent_id=folder;
        file->storage_id=store;
        file->filetype=LIBMTP_FILETYPE_UNKNOWN;
        int failed = !file->filename ||
            LIBMTP_Send_File_From_Handler(dev, supply, &left, file, NULL, NULL) != 0 ||
            left || !file->item_id;
        LIBMTP_destroy_file_t(file);
        if (failed || !send_length(i) || fflush(wire)) return 13;
    }
    return 0;
}

int main(int argc, char **argv) {
    pid_t owner=getppid();
    if ((argc!=3 && !(argc==4 && !strcmp(argv[3],"export"))) || owner<=1 || prctl(PR_SET_PDEATHSIG,SIGKILL) || getppid()!=owner) return 2;
    signal(SIGPIPE,SIG_IGN);
    wire=fdopen(dup(STDOUT_FILENO),"wb");
    if (!wire || dup2(STDERR_FILENO,STDOUT_FILENO)<0) return 2;
    LIBMTP_Init();
    LIBMTP_raw_device_t *devices=NULL;
    int count=0;
    if (LIBMTP_Detect_Raw_Devices(&devices,&count)!=LIBMTP_ERROR_NONE) return 3;
    LIBMTP_mtpdevice_t *dev=NULL;
    for (int i=0;i<count;i++) {
        if (devices[i].bus_location==strtoul(argv[1],NULL,10) && devices[i].devnum==strtoul(argv[2],NULL,10)){
            dev=argc==4 ? LIBMTP_Open_Raw_Device_Uncached(&devices[i]) : LIBMTP_Open_Raw_Device(&devices[i]);
            break;
        }
    }
    free(devices);
    if (!dev) return 4;
    if (argc==4) {
        int status=export_batch(dev);
        LIBMTP_Release_Device(dev);
        return status;
    }
    int watching = LIBMTP_Read_Event_Async(dev, event_received, NULL) == 0;
    LIBMTP_Clear_Errorstack(dev);
    LIBMTP_folder_t *tree = LIBMTP_Get_Folder_List(dev);
    if (!tree && LIBMTP_Get_Errorstack(dev)) return 5;
    uint32_t move = LIBMTP_Check_Capability(dev, LIBMTP_DEVICECAP_MoveObject) == 1;
    // MTP3 adds a UTC modification day per file. Legacy clients request MTP2.
    const int dates = getenv("HICS_MTP_DATES") != NULL;
    if (!send_length(dates ? 0x3350544d : 0x3250544d) || !send_length(move) || !write_tree(tree, 0, 1) || !send_length(0)) return 6;
    if (tree) LIBMTP_destroy_folder_t(tree);
    qsort(folders, folder_count, sizeof folders[0], compare_id);
    for (size_t i=1; i<folder_count; ++i)
        if (folders[i-1].id == folders[i].id) return 6;
    LIBMTP_file_t *list=LIBMTP_Get_Filelisting_With_Callback(dev,NULL,NULL);
    if (!list && LIBMTP_Get_Errorstack(dev)) return 5;
    uint32_t ids[10000];
    size_t total=0;
    while (list) {
        LIBMTP_file_t *file=list;
        list=file->next;
        file->next=NULL;
        if (file->filetype!=LIBMTP_FILETYPE_FOLDER && file->filename) {
            size_t n=strlen(file->filename);
            if (!n || n>4096 || total>=10000) return 6;
            ids[total++]=file->item_id;
            uint64_t size=htole64(file->filesize);
            struct folder_slot key = {file->parent_id, 0};
            struct folder_slot *found = bsearch(&key, folders, folder_count, sizeof key, compare_id);
            if (!found && key.id != 0 && key.id != UINT32_MAX) return 6;
            if (!send_length((uint32_t)n) || !send_length(found ? found->slot : 0) ||
                fwrite(file->filename,1,n,wire)!=n ||
                fwrite(&size,sizeof size,1,wire)!=1) return 7;
            if (dates) {
                struct tm t;
                uint32_t day = 0;
                time_t stamp = file->modificationdate;
                if (!stamp) {
                    char *raw = LIBMTP_Get_String_From_Object(dev, file->item_id, LIBMTP_PROPERTY_DateModified);
                    struct tm parsed = {0};
                    if (raw && strptime(raw, "%Y%m%dT%H%M%S", &parsed)) stamp = timegm(&parsed);
                    free(raw);
                }
                if (stamp > 0 && gmtime_r(&stamp, &t) && t.tm_year <= 8099)
                    day = (t.tm_year + 1900) * 10000 + (t.tm_mon + 1) * 100 + t.tm_mday;
                if (!send_length(day)) return 7;
            }
        }
        LIBMTP_destroy_file_t(file);
    }
    if (!send_length(0) || fflush(wire)) return 8;
    int result=0;
    uint32_t request;
    while (input_ready(watching) && fread(&request,sizeof request,1,stdin)==1) {
        uint32_t index=le32toh(request);
        if (index>=total || LIBMTP_Get_File_To_Handler(dev,ids[index],put,NULL,NULL,NULL)
            || invalidated || !flush_frame() || !send_length(0) || fflush(wire)) { result=9; break; }
    }
    LIBMTP_Release_Device(dev);
    return invalidated ? 11 : result;
}
