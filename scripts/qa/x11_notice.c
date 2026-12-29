/* Independent XDamage log for one synthetic reader on its private Xvfb. */
#define main b06_motion_main
#include "x11_motion.c"
#undef main
typedef struct {short x, y; unsigned short width, height;} Rectangle;
typedef struct {
    int type;
    unsigned long serial;
    int send_event;
    Display *display;
    unsigned long drawable, damage;
    int level;
    int more;
    unsigned long timestamp;
    Rectangle area, geometry;
} Notification;
typedef union {int type; Notification event; long pad[24];} Event;
extern int XSync(Display *, int);
extern int XNextEvent(Display *, Event *);
extern int XPending(Display *);
extern int XDamageQueryExtension(Display *, int *, int *);
extern int XDamageQueryVersion(Display *, int *, int *);
extern unsigned long XDamageCreate(Display *, unsigned long, int);
extern void XDamageDestroy(Display *, unsigned long);

int main(int argc,char **argv) {
    Display *d=private_display(argc,argv);
    int major=1,minor=1,base=0,error=0;
    assert(XDamageQueryExtension(d,&base,&error));
    assert(XDamageQueryVersion(d,&major,&minor) && major==1);
    FILE *subject=file(".","subject.txt","r");
    unsigned long w;
    assert(fscanf(subject,"%lx",&w)==1 && w && w!=XDefaultRootWindow(d));
    fclose(subject);
    int x,y,side;
    FILE *area=file(".","area.txt","r");
    assert(fscanf(area,"%d %d %d",&x,&y,&side)==3);
    assert(side>=192 && side<=384 && side%48==0 && x>=0 && y>=0 && x<=1280-side && y<=800-side);
    fclose(area);
    int opaque=load_art(".",side);
    FILE *errors=file(".","event-errors.csv","wx");
    fputs("begin_us,end_us,runs\n",errors);
    FILE *out=file(".","updates.csv","wx");
    fputs("received_us,server_ms,left,top,width,height,parts,end_us,frame,black,unmatched\n",out);
    /* Damage to a shaped window can arrive as many clipped rectangles.
     * Preserve every part and its group, including the initial mask. */
    FILE *pieces=file(".","rectangles.csv","wx");
    fputs("update,part,more,server_ms,left,top,width,height\n",pieces);
    unsigned long mark=XDamageCreate(d,w,0);
    assert(mark);
    XSync(d,0);
    unsigned long long deadline=now_us()+230000000;
    int events=0,missed=0,parts=0;
    for(;;) {
        int final=present(".","done");
        if (final) XSync(d,0);
        assert(now_us()<deadline);
        while (XPending(d)>0) {
            Event event;
            XNextEvent(d,&event);
            Notification *e=&event.event;
            if (e->type!=base) continue;
            assert(!e->send_event && e->level==0 && e->damage==mark && e->drawable==w);
            ++parts;
            assert(parts<=side*side);
            fprintf(pieces,"%d,%d,%d,%lu,%d,%d,%u,%u\n",events,parts,e->more,e->timestamp,
                    e->area.x,e->area.y,e->area.width,e->area.height);
            /* Only the last part ends this update. */
            if (e->more) continue;
            unsigned long long start=now_us();
            XImage *image=XGetImage(d,XDefaultRootWindow(d),x,y,side,side,~0UL,z_pixmap);
            unsigned long long end=now_us();
            assert(image);
            int id=classify(image,side,opaque);
            int black=0,other=0;
            if(id<0) {
                failure(errors,image,side,opaque,start,end,&black,&other);
                ++missed;
            }
            XDestroyImage(image);
            fprintf(out,"%llu,%lu,%d,%d,%u,%u,%d,%llu,%d,%d,%d\n",start,e->timestamp,e->area.x,e->area.y,
                    e->area.width,e->area.height,parts,end,id,black,other);
            if (!events) signal_ready(".","notifying");
            parts=0;
            ++events;
            assert(events<=20000);
        }
        if (final)break;
        pause_ms(2);
    }
    assert(parts==0 && fclose(out)==0 && fclose(errors)==0 && fclose(pieces)==0);
    XDamageDestroy(d,mark);
    XCloseDisplay(d);
    printf("%d damage groups\n",events);
    return events==0 || missed>0;
}
