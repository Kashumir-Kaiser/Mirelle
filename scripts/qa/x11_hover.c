/* Independent exact reads of one synthetic reader in private Xvfb.
 * Capture must not stop while another sample is being identified. The
 * fixed queue holds at most 64 images, never discards one and is drained
 * before reporting. Raw pixels never leave the observer process. */
#define main b06_motion_main
#include "x11_motion.c"
#undef main
#include <errno.h>
#include <pthread.h>
#include <semaphore.h>
#include <stdatomic.h>

extern int XInitThreads(void);

enum { capacity = 64 };
typedef struct {
    unsigned long long start, end;
    XImage *image;
    int last;
} Sample;

static Sample pending[capacity];
static sem_t slots, available;
static int side, checked, total, missed;
static atomic_int stop_early;

static void take(sem_t *sem) {
    while (sem_wait(sem)!=0) assert(errno==EINTR);
}

static void *identify(void *unused) {
    (void)unused;
    FILE *trace=file(".","reads.csv","wx");
    FILE *errors=file(".","errors.csv","wx");
    FILE *timing=file(".","processing.csv","wx");
    fprintf(trace,"start_us,end_us,frame,black,unmatched\n");
    fprintf(errors,"begin_us,end_us,runs\n");
    fprintf(timing,"read,start_us,end_us,checking_us,checked_us\n");
    for (;;) {
        take(&available);
        Sample s=pending[total%capacity];
        unsigned long long checking=now_us();
        int id=classify(s.image,side,checked);
        int black=0,other=0;
        if (id<0) {
            failure(errors,s.image,side,checked,s.start,s.end,&black,&other);
            if (++missed>=75) atomic_store(&stop_early,1);
        }
        XDestroyImage(s.image);
#ifdef MIRELLE_CLASSIFIER_DELAY
        /* Test-only control. Delay the first identified Look pose. */
        static int delayed;
        if (!delayed && id==1) {
            delayed=1;
            pause_ms(MIRELLE_CLASSIFIER_DELAY);
        }
#endif
        fprintf(trace,"%llu,%llu,%d,%d,%d\n",s.start,s.end,id,black,other);
        fprintf(timing,"%d,%llu,%llu,%llu,%llu\n",total,s.start,s.end,checking,now_us());
        if (!total++) signal_ready(".","ready");
        assert(sem_post(&slots)==0);
        if (s.last) break;
    }
    assert(fclose(trace)==0 && fclose(errors)==0 && fclose(timing)==0);
    return NULL;
}

int main(int argc,char **argv) {
    assert(XInitThreads());
    Display *d=private_display(argc,argv);
    unsigned long root=XDefaultRootWindow(d);
    int x,y;
    FILE *area=file(".","area.txt","r");
    assert(fscanf(area,"%d %d %d",&x,&y,&side)==3);
    assert(side>=192 && side<=384 && side%48==0 && x>=0 && y>=0 && x<=1280-side && y<=800-side);
    fclose(area);
    checked=load_art(".",side);
    printf("Exact RGB %d\n",checked);
    fflush(stdout);
    pthread_t worker;
    assert(sem_init(&slots,0,capacity)==0 && sem_init(&available,0,0)==0);
    assert(pthread_create(&worker,NULL,identify,NULL)==0);
    unsigned long long until=now_us()+225000000;
    int number=0;
    for (;;) {
        take(&slots);
        Sample *s=&pending[number++%capacity];
        int final=present(".","done") || atomic_load(&stop_early);
        s->last=final;
        s->start=now_us();
        assert(s->start<until);
        s->image=XGetImage(d,root,x,y,side,side,~0UL,z_pixmap);
        s->end=now_us();
        assert(s->image);
        unsigned long long next=s->start+4000;
        assert(sem_post(&available)==0);
        if (final) break;
        /* Target one start every 4 ms. If a read ran late, resume
         * immediately instead of appending a fixed wait to the stall. */
        struct timespec due={(time_t)(next/1000000), (long)(next%1000000)*1000};
        int rc;
        do rc=clock_nanosleep(CLOCK_MONOTONIC,TIMER_ABSTIME,&due,NULL); while(rc==EINTR);
        assert(rc==0);
    }
    assert(pthread_join(worker,NULL)==0 && total==number);
    assert(sem_destroy(&slots)==0 && sem_destroy(&available)==0);
    XCloseDisplay(d);
    printf("%d reads, %d unidentified\n",total,missed);
    return missed!=0;
}
