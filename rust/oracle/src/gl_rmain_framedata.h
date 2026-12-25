// What the memory for one frame in gl_rmain.c needs from the rest of that file, see build.rs. Both
// versions change settings and count, so the one in C has its own.

extern cvar_t c_r_framedatasize;
extern cvar_t c_r_buffermegs[R_BUFFERDATA_COUNT];
extern r_refdef_t c_r_refdef;
extern int r_uniformbufferalignment;
#define r_framedatasize c_r_framedatasize
#define r_buffermegs c_r_buffermegs
#define r_refdef c_r_refdef
