// What the function for search trees in model_brush.c needs from the rest of the engine, see build.rs.

int c_BIH_Build(bih_t *bih, int numleafs, bih_leaf_t *leafs, int maxnodes, bih_node_t *nodes, int *temp_leafsort, int *temp_leafsortscratch);
#undef BIH_Build
#define BIH_Build c_BIH_Build
