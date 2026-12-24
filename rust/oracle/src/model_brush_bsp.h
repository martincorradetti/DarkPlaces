// What the search for places in model_brush.c needs from the rest of that file, see build.rs.

extern cvar_t mod_q3bsp_tracelineofsight_brushes;

// Memory of the tests has no header.
size_t oracle_memory_size(void *data);
#define Mem_Size oracle_memory_size
