// A cancellable, read-only libmtp session. Object IDs stay inside this process.
// MTP2: magic, move support, directory records (parent slot, name), zero, then
// file records (parent slot, name, size), zero. Root is slot zero.
// Request by list index. Stream length-prefixed blocks terminated by zero.
#define _GNU_SOURCE
#include <libmtp.h>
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

int main(int argc, char **argv) {
    pid_t owner=getppid();
    if (argc!=3 || owner<=1 || prctl(PR_SET_PDEATHSIG,SIGKILL) || getppid()!=owner) return 2;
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
            dev=LIBMTP_Open_Raw_Device(&devices[i]);
            break;
        }
    }
    free(devices);
    if (!dev) return 4;
    int watching = LIBMTP_Read_Event_Async(dev, event_received, NULL) == 0;
    LIBMTP_Clear_Errorstack(dev);
    LIBMTP_folder_t *tree = LIBMTP_Get_Folder_List(dev);
    if (!tree && LIBMTP_Get_Errorstack(dev)) return 5;
    uint32_t move = LIBMTP_Check_Capability(dev, LIBMTP_DEVICECAP_MoveObject) == 1;
    if (!send_length(0x3250544d) || !send_length(move) || !write_tree(tree, 0, 1) || !send_length(0)) return 6;
    if (tree) LIBMTP_destroy_folder_t(tree);
    qsort(folders, folder_count, sizeof folders[0], compare_id);
    for (size_t i=1; i<folder_count; ++i)
        if (folders[i-1].id == folders[i].id) return 6;
    LIBMTP_file_t *list=LIBMTP_Get_Filelisting(dev);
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
