// What the functions for triangles in model_shared.c need from the rest of the engine, see build.rs.
// The headers have the rest of it, and engine.c.

// The blocks of memory here don't have the header that zone.h looks at.
size_t oracle_memory_size(void *data);
#define Mem_Size oracle_memory_size
