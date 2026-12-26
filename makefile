#####  DP_MAKE_TARGET autodetection and arch specific variables #####

ifndef DP_MAKE_TARGET

# Win32
ifdef WINDIR
	DP_MAKE_TARGET=mingw
else

# UNIXes
DP_ARCH:=$(shell uname)
ifneq ($(filter %BSD,$(DP_ARCH)),)
	DP_MAKE_TARGET=bsd
else
ifeq ($(DP_ARCH), Darwin)
	DP_MAKE_TARGET=macosx
else
ifeq ($(DP_ARCH), SunOS)
	DP_MAKE_TARGET=sunos
else
	DP_MAKE_TARGET=linux

endif  # ifeq ($(DP_ARCH), SunOS)
endif  # ifeq ($(DP_ARCH), Darwin)
endif  # ifneq ($(filter %BSD,$(DP_ARCH)),)
endif  # ifdef windir
endif  # ifndef DP_MAKE_TARGET

# If we're targeting an x86 CPU we want to enable DP_SSE (CFLAGS_SSE and SSE2)
ifeq ($(DP_MAKE_TARGET), mingw)
	DP_SSE:=1
else ifeq ($(OS),Windows_NT)
	ifeq ($(PROCESSOR_ARCHITECTURE),AMD64)
		DP_SSE:=1
	else ifeq ($(PROCESSOR_ARCHITEW6432),AMD64)
		DP_SSE:=1
	else ifeq ($(PROCESSOR_ARCHITECTURE),x86)
		DP_SSE:=1
	else
		DP_SSE:=0
	endif
else
	DP_MACHINE:=$(shell uname -m)
	ifeq ($(DP_MACHINE),x86_64)
		DP_SSE:=1
	else ifeq ($(DP_MACHINE),i686)
		DP_SSE:=1
	else ifeq ($(DP_MACHINE),i386)
		DP_SSE:=1
	else
		DP_SSE:=0
	endif
endif

# Makefile name
MAKEFILE=makefile

# Commands
ifdef windir
	CMD_RM=del
	CMD_CP=copy /y
	CMD_MKDIR=mkdir
else
	CMD_RM=$(CMD_UNIXRM)
	CMD_CP=$(CMD_UNIXCP)
	CMD_MKDIR=$(CMD_UNIXMKDIR)
endif

# default targets
TARGETS_DEBUG=sv-debug sdl-debug
TARGETS_PROFILE=sv-profile sdl-profile
TARGETS_RELEASE=sv-release sdl-release
TARGETS_RELEASE_PROFILE=sv-release-profile sdl-release-profile
TARGETS_NEXUIZ=sv-nexuiz sdl-nexuiz


###### Optional features #####
DP_VIDEO_CAPTURE?=enabled
ifeq ($(DP_VIDEO_CAPTURE), enabled)
	CFLAGS_VIDEO_CAPTURE=-DCONFIG_VIDEO_CAPTURE
else
	CFLAGS_VIDEO_CAPTURE=
endif

# C files that have a Rust replacement in rust/, see rust/README.md
#   DP_RUST=disabled          build all of them from C (default)
#   DP_RUST=enabled           use every Rust replacement
#   DP_RUST="com_crc16 ..."   use only the ones listed
DP_RUST?=disabled
MIGRATED=bih cd_shared cl_collision cl_demo cl_ents cl_ents4 cl_ents5 cl_ents_nq cl_ents_qw collision com_crc16 com_ents com_ents4 com_game com_infostring com_msg csprogs curves cvar dpvsimpledecode filematch fractalnoise hmac image mathlib matrixlib mdfour meshqueue mod_skeletal_animatevertices_generic mod_skeletal_animatevertices_sse model_alias model_sprite palette phys polygon portals protocol prvm_edict prvm_exec r_explosion r_lightning r_modules r_sky r_stats r_sprites sv_demo sv_ents sv_ents4 sv_ents5 sv_ents_csqc sv_ents_nq sv_move sv_save svbsp taskqueue utf8lib wad world zone
# The same for files that only the client has
MIGRATED_CLIENT=cap_avi cap_ogg snd_mem snd_mix snd_ogg snd_sdl snd_wav snd_xmp thread_sdl
# C files of which only a part has a Rust replacement, and a name for that part. DP_RUST has an
# underscore in place of the slash. The file leaves the part out if DP_RUST_ and this name in upper
# case is defined, for example DP_RUST_MODEL_BRUSH_TRACE.
MIGRATED_PARTS=fs/files gl_rmain/framedata model_brush/bsp model_brush/hulls model_brush/portals model_brush/quake3 model_brush/trace model_brush/tree model_shared/geometry model_shared/materials model_shared/mesh prvm_cmds/buffers
MIGRATED_ALL=$(MIGRATED) $(MIGRATED_CLIENT) $(subst /,_,$(MIGRATED_PARTS))
ifeq ($(DP_RUST), disabled)
	RUST_MODULES=
else ifeq ($(DP_RUST), enabled)
	RUST_MODULES=$(MIGRATED_ALL)
else
	RUST_MODULES=$(filter $(DP_RUST),$(MIGRATED_ALL))
endif
# Which version of zone.c, the memory system, is used, whatever DP_RUST says
#   DP_ALLOC=c       from C
#   DP_ALLOC=rust    the Rust replacement
DP_ALLOC?=
ifeq ($(DP_ALLOC), c)
	RUST_MODULES:=$(filter-out zone,$(RUST_MODULES))
else ifeq ($(DP_ALLOC), rust)
	RUST_MODULES:=$(filter-out zone,$(RUST_MODULES)) zone
else ifneq ($(DP_ALLOC),)
$(error DP_ALLOC: choose c or rust, or leave it empty to follow DP_RUST)
endif
# With DP_ALLOC_DIAG=1, the Rust memory system can find out more about each block. -memdebug on
# the command line of the engine chooses what. This makes each block larger.
DP_ALLOC_DIAG?=
ifneq ($(filter-out 0 1,$(DP_ALLOC_DIAG)),)
$(error DP_ALLOC_DIAG: choose 0 or 1)
endif
ifeq ($(DP_ALLOC_DIAG), 1)
ifeq ($(filter zone,$(RUST_MODULES)),)
$(error DP_ALLOC_DIAG: only the Rust memory system has this, so choose DP_ALLOC=rust)
endif
	RUST_MODULES+=memory_diagnostics
endif
# DP_SANITIZE=address builds with AddressSanitizer, which finds wrong uses of memory in C code. The
# diagnostic memory system tells it about each block.
DP_SANITIZE?=
CFLAGS_SANITIZE=
ifneq ($(filter-out address,$(DP_SANITIZE)),)
$(error DP_SANITIZE: choose address, or leave it empty)
endif
ifeq ($(DP_SANITIZE), address)
ifneq ($(DP_ALLOC_DIAG), 1)
$(error DP_SANITIZE: it only knows the blocks of the memory system with DP_ALLOC_DIAG=1)
endif
	RUST_MODULES+=memory_asan
	CFLAGS_SANITIZE=-fsanitize=address -fno-omit-frame-pointer -g
endif
# The Rust versions of csprogs.c and world.c don't support the physics engine.
ifneq ($(DP_LINK_ODE),)
	RUST_MODULES:=$(filter-out csprogs world,$(RUST_MODULES))
endif
ifneq ($(filter-out disabled enabled $(MIGRATED_ALL),$(DP_RUST)),)
$(error DP_RUST: no Rust replacement for '$(filter-out $(MIGRATED_ALL),$(DP_RUST))', choose from: $(MIGRATED_ALL))
endif
# The Rust version of snd_ogg.c always loads its library when the engine starts. sys.h also sets this
# for Android and iOS, which this makefile has no targets for.
ifneq ($(findstring LINK_TO_LIBVORBIS,$(CC) $(CFLAGS_EXTRA)),)
	RUST_MODULES:=$(filter-out snd_ogg,$(RUST_MODULES))
endif
# The Rust version of the loader for Quake 3 maps calls those of the other parts directly.
ifneq ($(filter model_brush_quake3,$(RUST_MODULES)),)
	RUST_MODULES:=$(sort $(RUST_MODULES) model_brush_bsp model_brush_portals model_brush_trace model_brush_tree)
endif
# The Rust version of the traces through maps of Quake 1 goes through their tree.
ifneq ($(filter model_brush_hulls,$(RUST_MODULES)),)
	RUST_MODULES:=$(sort $(RUST_MODULES) model_brush_bsp)
endif
# The Rust versions of these call that of collision.c directly, so they come together.
ifneq ($(filter model_alias model_brush_hulls model_brush_trace model_brush_tree,$(RUST_MODULES)),)
	RUST_MODULES:=$(filter-out collision,$(RUST_MODULES)) collision
endif
OBJ_MIGRATED=$(addsuffix .o,$(filter-out $(RUST_MODULES),$(MIGRATED)))
OBJ_MIGRATED_CLIENT=$(addsuffix .o,$(filter-out $(RUST_MODULES),$(MIGRATED_CLIENT)))
# Set below, because it depends on DP_LINK_XMP.
OBJ_MIGRATED_CLIENT:=$(filter-out snd_xmp.o,$(OBJ_MIGRATED_CLIENT))
# Neither version is needed without this.
ifneq ($(DP_VIDEO_CAPTURE), enabled)
	RUST_MODULES:=$(filter-out cap_avi cap_ogg,$(RUST_MODULES))
	OBJ_MIGRATED_CLIENT:=$(filter-out cap_avi.o cap_ogg.o,$(OBJ_MIGRATED_CLIENT))
endif
# These need some help from C
ifneq ($(filter cd_shared cl_collision cl_demo cl_ents cl_ents4 cl_ents5 cl_ents_nq cl_ents_qw com_game csprogs cvar gl_rmain_framedata image model_alias model_brush_bsp model_brush_hulls model_brush_quake3 model_shared_geometry model_shared_materials model_shared_mesh model_sprite phys prvm_cmds_buffers prvm_edict prvm_exec r_explosion r_lightning r_sky r_stats r_sprites sv_ents sv_ents_csqc sv_save zone,$(RUST_MODULES)),)
	OBJ_MIGRATED+=bridge_common.o
endif
ifneq ($(filter cap_avi cap_ogg snd_mem snd_mix,$(RUST_MODULES)),)
	OBJ_MIGRATED_CLIENT+=bridge.o
endif
ifneq ($(filter snd_sdl thread_sdl,$(RUST_MODULES)),)
	OBJ_MIGRATED_CLIENT+=bridge_sdl.o
endif

# Linux configuration
ifeq ($(DP_MAKE_TARGET), linux)
	OBJ_ICON=
	OBJ_ICON_NEXUIZ=

	LDFLAGS_SV=$(LDFLAGS_LINUXSV)
	LDFLAGS_SDL=$(LDFLAGS_LINUXSDL)

	SDLCONFIG_CFLAGS=$(SDLCONFIG_UNIXCFLAGS) $(SDLCONFIG_UNIXCFLAGS_X11)
	SDLCONFIG_LIBS=$(SDLCONFIG_UNIXLIBS) $(SDLCONFIG_UNIXLIBS_X11)
	SDLCONFIG_STATICLIBS=$(SDLCONFIG_UNIXSTATICLIBS) $(SDLCONFIG_UNIXSTATICLIBS_X11)

	EXE_SV=$(EXE_UNIXSV)
	EXE_SDL=$(EXE_UNIXSDL)
	EXE_SVNEXUIZ=$(EXE_UNIXSVNEXUIZ)
	EXE_SDLNEXUIZ=$(EXE_UNIXSDLNEXUIZ)

	DP_LINK_SDL?=shared
	DP_LINK_ZLIB?=shared
	DP_LINK_JPEG?=shared
	DP_LINK_ODE?=
	DP_LINK_CRYPTO?=dlopen
	DP_LINK_CRYPTO_RIJNDAEL?=dlopen
	DP_LINK_XMP?=dlopen
endif

ifeq ($(DP_MAKE_TARGET), wasm)
	MAKE=emmake make
# 	CFLAGS_EXTRA+=--use-port=sdl2 \
# 	              --use-port=libpng \
# 	              --use-port=libjpeg \
# 	              --use-port=zlib \
# 	              -DNOSUPPORTIPV6 \
# 	              -DUSE_GLES2
	CFLAGS_EXTRA+=-s USE_SDL=2 \
	              -s USE_LIBPNG=1 \
	              -s USE_LIBJPEG=1 \
	              -s USE_ZLIB=1 \
	              -DNOSUPPORTIPV6 \
	              -DUSE_GLES2

	SDLCONFIG_CFLAGS=$(SDLCONFIG_UNIXCFLAGS) $(SDLCONFIG_UNIXCFLAGS_X11)
	SDLCONFIG_LIBS=$(SDLCONFIG_UNIXLIBS) $(SDLCONFIG_UNIXLIBS_X11)
	SDLCONFIG_STATICLIBS=$(SDLCONFIG_UNIXSTATICLIBS) $(SDLCONFIG_UNIXSTATICLIBS_X11)
	DP_SSE=0

	DP_LINK_SDL?=shared
	DP_LINK_ZLIB?=shared
	DP_LINK_JPEG?=dlopen
	DP_LINK_ODE?=
	DP_LINK_CRYPTO?=dlopen
	DP_LINK_CRYPTO_RIJNDAEL?=dlopen
	DP_LINK_XMP?=dlopen
endif

# Mac OS X configuration
ifeq ($(DP_MAKE_TARGET), macosx)
	OBJ_ICON=
	OBJ_ICON_NEXUIZ=

	LDFLAGS_SV=$(LDFLAGS_MACOSXSV)
	LDFLAGS_SDL=$(LDFLAGS_MACOSXSDL)

	SDLCONFIG_CFLAGS=$(SDLCONFIG_MACOSXCFLAGS)
	SDLCONFIG_LIBS=$(SDLCONFIG_MACOSXLIBS)
	SDLCONFIG_STATICLIBS=$(SDLCONFIG_MACOSXSTATICLIBS)

	EXE_SV=$(EXE_UNIXSV)
	EXE_SDL=$(EXE_UNIXSDL)
	EXE_SVNEXUIZ=$(EXE_UNIXSVNEXUIZ)
	EXE_SDLNEXUIZ=$(EXE_UNIXSDLNEXUIZ)

	ifeq ($(word 2, $(filter -arch, $(CC))), -arch)
		CFLAGS_MAKEDEP=
	endif

	DP_LINK_SDL?=shared
	DP_LINK_ZLIB?=shared
	DP_LINK_JPEG?=dlopen
	DP_LINK_ODE?=
	DP_LINK_CRYPTO?=dlopen
	DP_LINK_CRYPTO_RIJNDAEL?=dlopen
	DP_LINK_XMP?=dlopen

	TARGETS_DEBUG=sv-debug sdl-debug
	TARGETS_PROFILE=sv-profile sdl-profile
	TARGETS_RELEASE=sv-release sdl-release
	TARGETS_RELEASE_PROFILE=sv-release-profile sdl-release-profile
	TARGETS_NEXUIZ=sv-nexuiz sdl-nexuiz
endif

# SunOS configuration (Solaris)
ifeq ($(DP_MAKE_TARGET), sunos)
	OBJ_ICON=
	OBJ_ICON_NEXUIZ=

	CFLAGS_EXTRA=$(CFLAGS_SUNOS)

	LDFLAGS_SV=$(LDFLAGS_SUNOSSV)
	LDFLAGS_SDL=$(LDFLAGS_SUNOSSDL)

	SDLCONFIG_CFLAGS=$(SDLCONFIG_UNIXCFLAGS) $(SDLCONFIG_UNIXCFLAGS_X11)
	SDLCONFIG_LIBS=$(SDLCONFIG_UNIXLIBS) $(SDLCONFIG_UNIXLIBS_X11)
	SDLCONFIG_STATICLIBS=$(SDLCONFIG_UNIXSTATICLIBS) $(SDLCONFIG_UNIXSTATICLIBS_X11)

	EXE_SV=$(EXE_UNIXSV)
	EXE_SDL=$(EXE_UNIXSDL)
	EXE_SVNEXUIZ=$(EXE_UNIXSVNEXUIZ)
	EXE_SDLNEXUIZ=$(EXE_UNIXSDLNEXUIZ)

	DP_LINK_SDL?=shared
	DP_LINK_ZLIB?=shared
	DP_LINK_JPEG?=shared
	DP_LINK_ODE?=
	DP_LINK_CRYPTO?=dlopen
	DP_LINK_CRYPTO_RIJNDAEL?=dlopen
	DP_LINK_XMP?=dlopen
endif

# BSD configuration
ifeq ($(DP_MAKE_TARGET), bsd)

	OBJ_ICON=
	OBJ_ICON_NEXUIZ=

	LDFLAGS_SV=$(LDFLAGS_BSDSV)
	LDFLAGS_SDL=$(LDFLAGS_BSDSDL)

	SDLCONFIG_CFLAGS=$(SDLCONFIG_UNIXCFLAGS) $(SDLCONFIG_UNIXCFLAGS_X11)
	SDLCONFIG_LIBS=$(SDLCONFIG_UNIXLIBS) $(SDLCONFIG_UNIXLIBS_X11)
	SDLCONFIG_STATICLIBS=$(SDLCONFIG_UNIXSTATICLIBS) $(SDLCONFIG_UNIXSTATICLIBS_X11)

	EXE_SV=$(EXE_UNIXSV)
	EXE_SDL=$(EXE_UNIXSDL)
	EXE_SVNEXUIZ=$(EXE_UNIXSVNEXUIZ)
	EXE_SDLNEXUIZ=$(EXE_UNIXSDLNEXUIZ)

	DP_LINK_SDL?=shared
	DP_LINK_ZLIB?=shared
	DP_LINK_JPEG?=shared
	DP_LINK_ODE?=
	DP_LINK_CRYPTO?=dlopen
	DP_LINK_CRYPTO_RIJNDAEL?=dlopen
	DP_LINK_XMP?=dlopen
endif

# Win32 configuration
ifeq ($(DP_MAKE_TARGET), mingw)
	OBJ_ICON=darkplaces.o
	OBJ_ICON_NEXUIZ=nexuiz.o

	LDFLAGS_SV=$(LDFLAGS_WINSV)
	LDFLAGS_SDL=$(LDFLAGS_WINSDL)

	SDLCONFIG_CFLAGS=$(SDLCONFIG_UNIXCFLAGS)
	SDLCONFIG_LIBS=$(SDLCONFIG_UNIXLIBS)
	SDLCONFIG_STATICLIBS=$(SDLCONFIG_UNIXSTATICLIBS)

	EXE_SV=$(EXE_WINSV)
	EXE_SDL=$(EXE_WINSDL)
	EXE_SVNEXUIZ=$(EXE_WINSVNEXUIZ)
	EXE_SDLNEXUIZ=$(EXE_WINSDLNEXUIZ)

	DP_LINK_SDL?=shared
	DP_LINK_ZLIB?=dlopen
	DP_LINK_JPEG?=shared
	DP_LINK_ODE?=
	DP_LINK_CRYPTO?=dlopen
	DP_LINK_CRYPTO_RIJNDAEL?=dlopen
	DP_LINK_XMP?=dlopen
endif


##### Library linking #####
# SDL2
SDL_CONFIG?=sdl2-config
SDLCONFIG_UNIXCFLAGS?=`$(SDL_CONFIG) --cflags`
SDLCONFIG_UNIXCFLAGS_X11?=
SDLCONFIG_UNIXLIBS?=`$(SDL_CONFIG) --libs`
SDLCONFIG_UNIXLIBS_X11?=-lX11
SDLCONFIG_UNIXSTATICLIBS?=`$(SDL_CONFIG) --static-libs`
SDLCONFIG_UNIXSTATICLIBS_X11?=-lX11
SDLCONFIG_MACOSXCFLAGS=$(SDLCONFIG_UNIXCFLAGS)
SDLCONFIG_MACOSXLIBS=$(SDLCONFIG_UNIXLIBS)
SDLCONFIG_MACOSXSTATICLIBS=$(SDLCONFIG_UNIXSTATICLIBS)
ifeq ($(DP_LINK_SDL), shared)
	SDL_LIBS=$(SDLCONFIG_LIBS)
else ifeq ($(DP_LINK_SDL), static)
	SDL_LIBS=$(SDLCONFIG_STATICLIBS)
else ifeq ($(DP_LINK_SDL), dlopen)
  $(error libSDL2 can only be used with shared or static linking)
endif

# zlib
ifeq ($(DP_LINK_ZLIB), shared)
	CFLAGS_LIBZ=-DLINK_TO_ZLIB
	LIB_Z=-lz
else ifeq ($(DP_LINK_ZLIB), static)
	CFLAGS_LIBZ=-DLINK_TO_ZLIB
	LIB_Z=-l:libz.a
else ifeq ($(DP_LINK_ZLIB), dlopen)
	CFLAGS_LIBZ=
	LIB_Z=
endif

# jpeg
ifeq ($(DP_LINK_JPEG), shared)
	CFLAGS_LIBJPEG=-DLINK_TO_LIBJPEG
	LIB_JPEG=-ljpeg
else ifeq ($(DP_LINK_JPEG), static)
	CFLAGS_LIBJPEG=-DLINK_TO_LIBJPEG
	LIB_JPEG=-l:libjpeg.a
else ifeq ($(DP_LINK_JPEG), dlopen)
	CFLAGS_LIBJPEG=
	LIB_JPEG=
endif

# ode
ifeq ($(DP_LINK_ODE), shared)
	ODE_CONFIG?=ode-config
	LIB_ODE=`$(ODE_CONFIG) --libs`
	CFLAGS_ODE=`$(ODE_CONFIG) --cflags` -DUSEODE -DLINK_TO_LIBODE
else ifeq ($(DP_LINK_ODE), static)
	# This is the configuration from Xonotic
	ODE_CONFIG?=ode-config
	LIB_ODE=-l:libode.a -lstdc++ -pthread
	CFLAGS_ODE=-DUSEODE -DLINK_TO_LIBODE -DdDOUBLE
else ifeq ($(DP_LINK_ODE), dlopen)
	LIB_ODE=
	CFLAGS_ODE=-DUSEODE
endif

# d0_blind_id
ifeq ($(DP_LINK_CRYPTO), shared)
	LIB_CRYPTO=-ld0_blind_id
	CFLAGS_CRYPTO=-DLINK_TO_CRYPTO
else ifeq ($(DP_LINK_CRYPTO), static)
	LIB_CRYPTO=-l:libd0_blind_id.a -lgmp
	CFLAGS_CRYPTO=-DLINK_TO_CRYPTO
else ifeq ($(DP_LINK_CRYPTO), static_inc_gmp)
	LIB_CRYPTO=-l:libd0_blind_id.a -l:libgmp.a
	CFLAGS_CRYPTO=-DLINK_TO_CRYPTO
else ifeq ($(DP_LINK_CRYPTO), dlopen)
	LIB_CRYPTO=
	CFLAGS_CRYPTO=
endif

# d0_rijndael
ifeq ($(DP_LINK_CRYPTO_RIJNDAEL), shared)
	LIB_CRYPTO_RIJNDAEL=-ld0_rijndael
	CFLAGS_CRYPTO_RIJNDAEL=-DLINK_TO_CRYPTO_RIJNDAEL
else ifeq ($(DP_LINK_CRYPTO_RIJNDAEL), static)
	LIB_CRYPTO_RIJNDAEL=-l:libd0_rijndael.a
	CFLAGS_CRYPTO_RIJNDAEL=-DLINK_TO_CRYPTO_RIJNDAEL
else ifeq ($(DP_LINK_CRYPTO_RIJNDAEL), dlopen)
	LIB_CRYPTO_RIJNDAEL=
	CFLAGS_CRYPTO_RIJNDAEL=
endif

# xmp
ifeq ($(DP_LINK_XMP), shared)
	OBJ_SND_XMP=snd_xmp.o
	LIB_SND_XMP=-lxmp
	CFLAGS_SND_XMP=-DUSEXMP -DLINK_TO_LIBXMP
else ifeq ($(DP_LINK_XMP), static)
	OBJ_SND_XMP=snd_xmp.o
	LIB_SND_XMP=-l:libxmp.a
	CFLAGS_SND_XMP=-DUSEXMP -DLINK_TO_LIBXMP
else ifeq ($(DP_LINK_XMP), dlopen)
	OBJ_SND_XMP=snd_xmp.o
	LIB_SND_XMP=
	CFLAGS_SND_XMP=-DUSEXMP
endif
# The Rust version always loads the library when the engine starts. sys.h also sets this for Android
# and iOS.
ifneq ($(DP_LINK_XMP)$(findstring LINK_TO_LIBXMP,$(CC) $(CFLAGS_EXTRA)), dlopen)
	RUST_MODULES:=$(filter-out snd_xmp,$(RUST_MODULES))
endif
ifneq ($(filter snd_xmp,$(RUST_MODULES)),)
	OBJ_SND_XMP=
endif


##### Extra CFLAGS #####
ifdef DP_FS_BASEDIR
	CFLAGS_FS=-DDP_FS_BASEDIR=\"$(DP_FS_BASEDIR)\"
else
	CFLAGS_FS=
endif

CFLAGS_PRELOAD=
ifneq ($(DP_MAKE_TARGET), mingw)
ifdef DP_PRELOAD_DEPENDENCIES
# DP_PRELOAD_DEPENDENCIES: when set, link against the libraries needed using -l
# dynamically so they won't get loaded at runtime using dlopen
	LDFLAGS_CL+=$(LDFLAGS_UNIXCL_PRELOAD)
	LDFLAGS_SV+=$(LDFLAGS_UNIXSV_PRELOAD)
	LDFLAGS_SDL+=$(LDFLAGS_UNIXSDL_PRELOAD)
	CFLAGS_PRELOAD=$(CFLAGS_UNIX_PRELOAD)
endif
endif

CFLAGS_NET=
# Systems without IPv6 support should uncomment this:
#CFLAGS_NET+=-DNOSUPPORTIPV6


##### GNU Make specific definitions #####

DO_LD=$(CC) $(CFLAGS_SANITIZE) -o ../../../$@ $(filter-out %.stamp,$^) $(LDFLAGS) $(LIBS_RUST)


##### Definitions shared by all makefiles #####
include makefile.inc


##### Rust replacements for C files #####
ifeq ($(LEVEL), 2)
EXES=$(EXE_SV) $(EXE_SDL) $(EXE_WASM) $(EXE_WASMJS) $(EXE_SVNEXUIZ) $(EXE_SDLNEXUIZ)

# The server doesn't have what the client's files need. Each executable is built in
# its own directory, with a Rust library of its own.
ifneq ($(filter $(EXE),$(EXE_SV) $(EXE_SVNEXUIZ)),)
	RUST_MODULES:=$(filter-out $(MIGRATED_CLIENT),$(RUST_MODULES))
endif

ifneq ($(strip $(RUST_MODULES)),)
CARGO?=cargo

# RUST_TARGET is the Rust name of the platform to build for. Empty means the
# machine that is building. Set it when cross-compiling for anything but Windows.
ifeq ($(DP_MAKE_TARGET), mingw)
	RUST_TARGET?=$(patsubst %-w64-mingw32,%-pc-windows-gnu,$(shell $(CC) -dumpmachine))
	# What the Rust standard library needs, from rustc --print native-static-libs
	LIBS_RUST=-lkernel32 -lntdll -luserenv -lws2_32 -ldbghelp -lsynchronization
endif
RUST_TARGET?=
LIB_RUST=rust-target/$(if $(RUST_TARGET),$(RUST_TARGET)/)release/libdp_ffi.a

# cargo decides what is out of date, and leaves the library alone if nothing is
.PHONY: cargo-build
$(LIB_RUST): cargo-build ;
cargo-build:
	+cd ../../../rust && $(CARGO) build --release --locked --package dp-ffi \
		--target-dir '$(CURDIR)/rust-target' $(if $(RUST_TARGET),--target $(RUST_TARGET)) \
		--no-default-features --features '$(RUST_MODULES)'

$(EXES): $(LIB_RUST)

bridge.o bridge_common.o bridge_sdl.o: %.o: ../../../rust/%.c
	$(DO_CC)
endif

# Relink when the selection changes, because then no object file has to be newer
ifneq ($(file <rust-modules.stamp),$(RUST_MODULES))
$(file >rust-modules.stamp,$(RUST_MODULES))
endif
$(EXES): $(wildcard rust-modules.stamp)

# Files that are partly replaced depend on the selection, too
OBJ_PARTS=$(sort $(patsubst %/,%.o,$(dir $(MIGRATED_PARTS))))
RUST_PARTS=$(strip $(filter $(subst /,_,$(MIGRATED_PARTS)),$(RUST_MODULES)))
CFLAGS_PARTS:=$(if $(RUST_PARTS),$(addprefix -DDP_RUST_,$(shell echo $(RUST_PARTS) | tr a-z A-Z)))
$(OBJ_PARTS): override CFLAGS+=$(CFLAGS_PARTS)
ifneq ($(strip $(file <parts.stamp)),$(CFLAGS_PARTS))
$(file >parts.stamp,$(CFLAGS_PARTS))
endif
$(OBJ_PARTS): $(wildcard parts.stamp)

# zone.h leaves out what the Rust version of the memory system has
ifneq ($(filter zone,$(RUST_MODULES)),)
override CFLAGS+=-DDP_RUST_ZONE
endif

# Recompile when the compiler or its flags change, because make only compares
# file times and would link objects built with different flags
OBJ_FLAGS=$(strip $(CC) $(WINDRES) $(CFLAGS) $(CFLAGS_ODE) $(CFLAGS_CRYPTO) $(CFLAGS_CRYPTO_RIJNDAEL) $(CFLAGS_SSE))
ifneq ($(strip $(file <flags.stamp)),$(OBJ_FLAGS))
$(file >flags.stamp,$(OBJ_FLAGS))
endif
$(sort $(filter %.o,$(OBJ_SV) $(OBJ_SDL) $(OBJ_WASM) $(OBJ_ICON) $(OBJ_ICON_NEXUIZ))): $(wildcard flags.stamp)
endif


##### Dependency files #####

-include *.d

# hack to deal with no-longer-needed .h files
%.h:
	@echo
	@echo "NOTE: file $@ mentioned in dependencies missing, continuing..."
	@echo "HINT: consider 'make clean'"
	@echo
