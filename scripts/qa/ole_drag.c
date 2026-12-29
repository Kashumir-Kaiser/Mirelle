/* Disposable acceptance test. Exercise the registered OLE drop target
 * from a separate, ordinary Shell client. Never actually drop a file. */
#define WIN32_LEAN_AND_MEAN
#define COBJMACROS
#include <windows.h>
#include <ole2.h>
#include <shlobj.h>
#include <shobjidl.h>
#include <stdio.h>
#include <stdlib.h>
#include <assert.h>

typedef struct {
    IDropSource source;
    LONG refs;
    ULONGLONG start, entered;
    unsigned callbacks, accepted;
} Drag;

static HRESULT WINAPI ask(IDropSource *p, REFIID iid, void **out) {
    if (!out) return E_POINTER;
    *out = NULL;
    if (!IsEqualIID(iid,&IID_IUnknown) && !IsEqualIID(iid,&IID_IDropSource)) return E_NOINTERFACE;
    *out=p;
    IDropSource_AddRef(p);
    return S_OK;
}
static ULONG WINAPI keep(IDropSource *p) {return InterlockedIncrement(&((Drag *)p)->refs);}
static ULONG WINAPI drop_ref(IDropSource *p) {return InterlockedDecrement(&((Drag *)p)->refs);}
static HRESULT WINAPI stay(IDropSource *p, BOOL esc, DWORD keys) {
    (void)keys;
    Drag *d=(Drag *)p;
    ULONGLONG now=GetTickCount64();
    if (esc || now-d->start >= 3000 || (d->entered && now-d->entered >= 320))
        return DRAGDROP_S_CANCEL;
    return S_OK;
}
static HRESULT WINAPI feedback(IDropSource *p, DWORD effect) {
    Drag *d=(Drag *)p;
    d->callbacks++;
    if (effect==DROPEFFECT_COPY) {
        if (!d->entered) d->entered=GetTickCount64();
        d->accepted++;
    }
    return DRAGDROP_S_USEDEFAULTCURSORS;
}
static IDropSourceVtbl source_ops={ask,keep,drop_ref,stay,feedback};

int wmain(int argc, wchar_t **argv) {
    wchar_t guard[10]={0};
    assert(GetEnvironmentVariableW(L"MIRELLE_DISPOSABLE_DESKTOP",guard,10)==1 && guard[0]==L'1');
    assert(argc==5);
    int x=_wtoi(argv[2]),y=_wtoi(argv[3]),plays=_wtoi(argv[4]);
    assert(x>=0 && y>=0 && x<1280 && y<800 && plays>0 && plays<=101);
    SetProcessDPIAware();
    assert(SUCCEEDED(OleInitialize(NULL)));
    BOOL animated=FALSE;
    BOOL supported=SystemParametersInfoW(SPI_GETCLIENTAREAANIMATION,0,&animated,0);
    printf("Motion %d %d\n",supported,animated);
    fflush(stdout);
    IShellItem *item=NULL;
    IDataObject *data=NULL;
    HRESULT result=SHCreateItemFromParsingName(argv[1],NULL,&IID_IShellItem,(void **)&item);
    assert(SUCCEEDED(result));
    result=IShellItem_BindToHandler(item,NULL,&BHID_DataObject,&IID_IDataObject,(void **)&data);
    assert(SUCCEEDED(result));
    FORMATETC fmt={CF_HDROP,NULL,DVASPECT_CONTENT,-1,TYMED_HGLOBAL};
    assert(IDataObject_QueryGetData(data,&fmt)==S_OK);
    assert(SetCursorPos(x,y));
    Sleep(80);
    POINT pt={x,y};
    HWND over=WindowFromPoint(pt);
    wchar_t label[100]={0};
    assert(over && GetWindowTextW(over,label,100)>0 && wcsstr(label,L"Choose files"));
    int error=0;
    for(int i=0;i<plays;++i) {
        printf("Ready %d\n",i);
        fflush(stdout);
        if (getchar()!='G') return 4;
        Drag d={{&source_ops},1,GetTickCount64(),0,0,0};
        DWORD result_effect=0;
        result=DoDragDrop(data,&d.source,DROPEFFECT_COPY,&result_effect);
        printf("Play %d %lx %lu %u %u %llu %llu\n",i,(unsigned long)result,result_effect,
               d.callbacks,d.accepted,d.entered ? d.entered-d.start:0,GetTickCount64()-d.start);
        fflush(stdout);
        if(result!=DRAGDROP_S_CANCEL || !d.entered || d.refs!=1 || d.accepted==0) {
            error=2;
            break;
        }

    }
    IDataObject_Release(data);
    IShellItem_Release(item);
    OleUninitialize();
    return error;
}
