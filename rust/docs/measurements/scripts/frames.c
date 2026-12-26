// LD_PRELOAD: counts frames and notes when each one ended. The engine gets OpenGL through SDL_GL_GetProcAddress;
// with NODRAW set, everything that makes a renderer draw is left out, so the profile shows the engine and not Mesa
#define _GNU_SOURCE
#include <dlfcn.h>
#include <string.h>
#include <stdlib.h>
#include <fcntl.h>
#include <unistd.h>
#include <sys/mman.h>
static void nop(void){}
void *SDL_GL_GetProcAddress(const char *n){
 static void*(*r)(const char*); if(!r) r=dlsym(RTLD_NEXT,"SDL_GL_GetProcAddress");
 static const char *d[]={"glDrawElements","glDrawRangeElements","glDrawArrays","glDrawElementsBaseVertex","glClear","glReadPixels","glCopyTexSubImage2D","glCopyTexImage2D","glBlitFramebuffer",0};
 void *p=r(n); if(!p||!getenv("NODRAW")) return p;
 for(int i=0;d[i];i++){ size_t l=strlen(d[i]); if(!strncmp(n,d[i],l)&&(!n[l]||!strcmp(n+l,"EXT")||!strcmp(n+l,"ARB"))) return (void*)nop; }
 return p; }
#include <time.h>
static unsigned *cnt; static unsigned long long *when_; static unsigned nw;
void SDL_GL_SwapWindow(void*w){
 static void(*r)(void*); static int nd;
 if(!cnt){ int f=open(getenv("FRAMECNT"),O_RDWR|O_CREAT,0644); ftruncate(f,4096); cnt=mmap(0,4096,PROT_READ|PROT_WRITE,MAP_SHARED,f,0); r=dlsym(RTLD_NEXT,"SDL_GL_SwapWindow"); nd=!!getenv("NODRAW"); }
 if(!when_){ char p[512]; strcpy(p,getenv("FRAMECNT")); strcat(p,".t"); int f=open(p,O_RDWR|O_CREAT,0644); ftruncate(f,8u<<20); when_=mmap(0,8u<<20,PROT_READ|PROT_WRITE,MAP_SHARED,f,0); }
 { struct timespec s; clock_gettime(CLOCK_MONOTONIC,&s); if(nw<(1u<<20)) when_[nw++]=s.tv_sec*1000000000ull+s.tv_nsec; }
 ++*cnt; if(!nd) r(w); }
