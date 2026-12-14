// Single read-only, root-only MTP test store for a disposable KVM guest.
// Both property operations are advertised. Count requests, not API calls.
#define _GNU_SOURCE
#include <endian.h>
#include <fcntl.h>
#include <linux/usb/functionfs.h>
#include <stdint.h>
#include <stdio.h>
#include <stdlib.h>
#include <string.h>
#include <unistd.h>

static void check(int ok, const char *what) {
    if (!ok) { perror(what); exit(2); }
}
static void send_all(int fd, const void *ptr, size_t n) {
    check(write(fd,ptr,n)==(ssize_t)n,"write");
}
static int endpoints(void) {
    // Full and high speed descriptors. The dummy controller never reaches
    // a physical USB bus.
    static const struct __attribute__((packed)) {
        struct usb_functionfs_descs_head_v2 header;
        uint32_t counts[2];
        unsigned char fs[30], hs[30];
    } desc = {
        {FUNCTIONFS_DESCRIPTORS_MAGIC_V2, 80, FUNCTIONFS_HAS_FS_DESC|FUNCTIONFS_HAS_HS_DESC},
        {4,4},
        {9,4,0,0,3,6,1,1,1, 7,5,0x81,2,64,0,0, 7,5,2,2,64,0,0, 7,5,0x83,3,16,0,8},
        {9,4,0,0,3,6,1,1,1, 7,5,0x81,2,0,2,0, 7,5,2,2,0,2,0, 7,5,0x83,3,16,0,8},
    };
    static const struct __attribute__((packed)) {
        struct usb_functionfs_strings_head header;
        uint16_t language;
        char name[4];
    } strings={{FUNCTIONFS_STRINGS_MAGIC,22,1,1},0x409,"MTP"};
    int control=open("/mnt/ep0",O_RDWR);
    check(control>=0,"ep0");
    send_all(control,&desc,sizeof desc);
    send_all(control,&strings,sizeof strings);
    return control;
}

static unsigned char packet[65536];
static size_t len;
static void append(const void *value,size_t n) {
    if(n>sizeof packet-len) exit(3);
    memcpy(packet+len,value,n);
    len+=n;
}
static void u16(uint16_t n){append(&n,2);}
static void u32(uint32_t n){append(&n,4);}
static void u64(uint64_t n){append(&n,8);}
static void string(const char *s){
    uint8_t count = strlen(s)+1;
    append(&count,1);
    do {u16(*s);} while (*s++);
}
static void properties(uint32_t id) {
    char name[32];
    snprintf(name,sizeof name,"photo-%03u.jpg",id);
    u32(id);u16(0xdc01);u16(6);u32(0x10001);
    u32(id);u16(0xdc02);u16(4);u16(0x3801);
    u32(id);u16(0xdc04);u16(8);u64(4096+id);
    u32(id);u16(0xdc07);u16(0xffff);string(name);
    u32(id);u16(0xdc09);u16(0xffff);string("20260101T000000");
    u32(id);u16(0xdc0b);u16(6);u32(0);
}
static void device_info(void){
    static const uint16_t ops[]={0x1001,0x1002,0x1003,0x1004,0x1005,0x1007,
        0x1008,0x1009,0x9801,0x9803,0x9805};
    u16(100);u32(6);u16(100);string("microsoft.com: 1.0;");u16(0);
    u32(sizeof ops/2);append(ops,sizeof ops);
    u32(0);u32(0);u32(0);u32(1);u16(0x3801);
    string("HICS");string("Virtual MTP");string("1");string("fixture");
}
int main(void) {
    if (access("/hics-guest",F_OK) || getuid()!=0) return 1;
    int control=endpoints();
    int in=open("/mnt/ep1",O_RDWR),out=open("/mnt/ep2",O_RDWR);
    check(in>=0 && out>=0 && open("/mnt/ep3",O_RDWR)>=0,"endpoints");
    check(close(creat("/ready",0600))==0,"ready");
    for (;;) {
        struct usb_functionfs_event event;
        check(read(control,&event,sizeof event)==sizeof event,"event");
        if (event.type==FUNCTIONFS_ENABLE) break;
    }
    uint32_t batches=0,singles=0;
    for (;;) {
        uint32_t command[128]={0};
        ssize_t bytes=read(out,command,sizeof command);
        check(bytes>=12 && command[0]==(uint32_t)bytes,"MTP frame");
        uint16_t op=command[1]>>16;
        uint32_t tx=command[2];
        uint16_t status=0x2001;
        len=0;u32(0);u16(2);u16(op);u32(tx);
        switch(op) {
        case 0x1001: device_info();break;
        case 0x1002: case 0x1003: break;
        case 0x1004: u32(1);u32(0x10001);break;
        case 0x1005:
            u16(3);u16(2);u16(1);u64(10000000);u64(2000000);u32(100);
            string("Test");string("Volume");break;
        case 0x1007:
            u32(100);for(uint32_t i=1;i<=100;i++)u32(i);break;
        case 0x9801:
            u32(6);u16(0xdc01);u16(0xdc02);u16(0xdc04);u16(0xdc07);u16(0xdc09);u16(0xdc0b);break;
        case 0x9805:
            batches++;
            if (command[3]!=UINT32_MAX) return 4;
            u32(600);for(uint32_t i=1;i<=100;i++)properties(i);break;
        case 0x9803: singles++;status=0x2005;break;
        default: status=0x2005;
        }
        fprintf(stderr,"MTP request %04x batches=%u singles=%u\n",op,batches,singles);
        if(len>12){
            uint32_t n=len;
            memcpy(packet,&n,4);
            send_all(in,packet,len);
        }
        len=0;u32(12);u16(3);u16(status);u32(tx);
        send_all(in,packet,len);
        if(op==0x1003) {
            if (batches!=1 || singles) return 5;
            check(close(creat("/batch-ok",0600))==0,"batch counter");
            for (;;) pause();
        }
    }
}
