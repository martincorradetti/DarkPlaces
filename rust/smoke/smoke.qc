// Server program for the engine smoke test (see smoke.py).
// Compiled with fteqcc. Every line it prints must be identical whether the
// engine was built from the C files or from their Rust replacements.

entity self, other, world;
float time, frametime;
string mapname;
float total_monsters;
float trace_allsolid, trace_startsolid, trace_fraction;
vector trace_endpos, trace_plane_normal;
float trace_plane_dist;
string trace_dphittexturename;
entity trace_ent;
vector v_forward, v_up, v_right;
void end_sys_globals;

// Settings, whose values the engine writes here. See SETTINGS_COMMANDS.
float autocvar_smoke_number;
vector autocvar_smoke_vector;
string autocvar_smoke_text = "from the program";
string dotranslate_smoke = "Texts can be\ntranslated.";
string dotranslate_other = "Nobody has translated this.";
float autocvar_sv_gravity;

.float modelindex;
.vector absmin, absmax;
.float movetype, solid;
.vector origin, velocity, angles;
.string classname, model;
.string message;
.vector mins, maxs, size;
.void() touch, think;
.float nextthink;
.entity groundentity, owner;
.float flags;
.vector view_ofs, v_angle;
.float fixangle, health;
.float frame, frame2, lerpfrac;
.float skin, effects, colormap, alpha, scale, glow_size, glow_color, glow_trail;
.vector colormod;
void end_sys_fields;
.entity chain;
.float number;
.entity enemy, goalentity;
.float ideal_yaw, yaw_speed;
.float(entity viewer, float changes) SendEntity;
.float SendFlags;
.float colormap, alpha;

void(vector ang) makevectors = #1;
void(entity e, vector o) setorigin = #2;
void(entity e, string m) setmodel = #3;
string(string s) precache_model = #20;
void(entity e, vector lo, vector hi) setsize = #4;
entity() spawn = #14;
entity(vector place, float radius) findradius = #22;
void(entity e) remove = #15;
float(float yaw, float distance) walkmove = #32;
float(entity e) checkbottom = #40;
void(float distance) movetogoal = #67;
float(entity e) nudgeoutofsolid = #567;
void(vector a, vector b, float nomonsters, entity ignore) traceline = #16;
string(float f) ftos = #26;
float(float f) floor = #37;
float(vector v) vlen = #12;
string(vector v) vtos = #27;
void(string command, ...) localcmd = #46;
vector(vector place) getlight = #92;
float(vector place, entity e) checkpvs = #240;
vector(vector direction) vectoangles = #51;
vector(string s) stov = #117;
void(vector direction) vectorvectors = #432;
void(vector a, vector lo, vector hi, vector b, float nomonsters, entity ignore) tracebox = #90;
void(string s, ...) print = #339;
string(string info, string key, string value, ...) infoadd = #226;
string(string info, string key) infoget = #227;
float(float ignorecase, string s, ...) crc16 = #494;
string(string digest, string s, ...) digest_hex = #639;
float(string pattern, float ignorecase, float quiet) search_begin = #444;
void(float search) search_end = #445;
float(float search) search_getsize = #446;
string(float search, float index) search_getfilename = #447;
float(string s, string pattern, float rule) matchpattern = #538;
float() buf_create = #460;
void(float list) buf_del = #461;
float(float list) buf_getsize = #462;
void(float from, float to) buf_copy = #463;
void(float list, float length, float backward) buf_sort = #464;
string(float list, string glue) buf_implode = #465;
string(float list, float place) bufstr_get = #466;
void(float list, float place, string s) bufstr_set = #467;
float(float list, string s, float order) bufstr_add = #468;
void(float list, float place) bufstr_free = #469;
void(float list, string prefix, string other) buf_cvarlist = #517;
float(string name, float list) buf_loadfile = #535;
float(float file, float list) buf_writefile = #536;
float(float list, string pattern, float rule, float start) bufstr_find = #537;
float(string name, float mode) fopen = #110;
void(float file) fclose = #111;
string(string format, ...) sprintf = #627;
void(string name, string value) cvar_set = #72;
float(string name) cvar = #45;
void(entity client, string s, ...) centerprint = #73;
float(string s) strlen = #114;
string(string s, float start, float length) substring = #116;
float(string s, float index) str2chr = #222;
string(float c, ...) chr2str = #223;
string(float chars, string s) strpad = #225;
string(string s, ...) strcat = #115;
string(string s) strzone = #118;
void(string s) strunzone = #119;
float(string s) strlennocol = #476;
string(string s) strtolower = #480;
string(string s) strtoupper = #481;
void(float to, float value) WriteByte = #52;
void(float to, float value) WriteShort = #54;
void(float to, float value) WriteCoord = #56;

float seed;
float frames;

// Deterministic pseudo random number in [0, 1); small enough to stay exact.
float() rnd =
{
	seed = seed * 421 + 1663;
	seed = seed - 7875 * floor(seed / 7875);
	return seed / 7875;
};

vector() rndpoint =
{
	vector v;
	v_x = rnd() * 1200 - 600;
	v_y = rnd() * 1200 - 600;
	v_z = rnd() * 600 - 300;
	return v;
};

void() hashes =
{
	print("SMOKE crc ", ftos(crc16(0, "123456789")), " ", ftos(crc16(0, "Hello World")), "\n");
	print("SMOKE crci ", ftos(crc16(1, "Hello World")), " ", ftos(crc16(1, "hello world")), "\n");
	print("SMOKE md4 ", digest_hex("MD4", "abc"), "\n");
	print("SMOKE md4 ", digest_hex("MD4", ""), "\n");
	print("SMOKE md4 ", digest_hex("MD4", "12345678901234567890123456789012345678901234567890123456789012345678901234567890"), "\n");
};

void() infostrings =
{
	string info;
	info = infoadd("", "name", "smoke");
	info = infoadd(info, "team", "red");
	info = infoadd(info, "name", "tester");
	print("SMOKE info ", info, " ", infoget(info, "name"), " ", infoget(info, "team"), "\n");
	print("SMOKE info ", infoadd(info, "team", ""), " ", infoget(info, "missing"), "\n");
};

// Looks for files. The pattern has to match directories and names, in any case.
void() files =
{
	local float search, i;
	search = search_begin("M?ps/*.*", 1, 1);
	i = 0;
	while (i < search_getsize(search))
	{
		print("SMOKE file ", search_getfilename(search, i), "\n");
		i = i + 1;
	}
	search_end(search);
	print("SMOKE match ", ftos(matchpattern("a/smoke.bsp", "?/*KE.b*", 5)), " ", ftos(matchpattern("a/smoke.bsp", "*.bsp", 5)), "\n");
};

// Takes text apart and changes it. The second one has a cut off character.
void(string s) text =
{
	local float i;
	print("SMOKE text ", ftos(strlen(s)), " ", ftos(strlennocol(s)), " [", strpad(24, s));
	print("] [", strpad(-24, s), "] ", strtoupper(s), " ", strtolower(s), "\n");
	i = 0;
	while (i < strlen(s))
	{
		print("SMOKE character ", ftos(str2chr(s, i)), " ", chr2str(str2chr(s, i)), " ", substring(s, i, 2), "\n");
		i = i + 1;
	}
	print("SMOKE end ", substring(s, -3, 2), "\n");
};

void() texts =
{
	text("^1Größe ^x0F8大^7");
	text(strcat("Жи ^z", substring("Ж", 0, 1), "zn"));
};

// Keeps texts, more than the first list has space for, and forgets some of them. Their places are
// used again. The temporary texts need more space than there is at first, too.
.string kept;
.entity following;
void() keep =
{
	local float i, round, sum;
	local entity first, keeper;
	first = world;
	i = 0;
	while (i < 200)
	{
		keeper = spawn();
		keeper.following = first;
		first = keeper;
		i = i + 1;
	}
	round = i = 0;
	while (round < 4)
	{
		keeper = first;
		while (keeper != world)
		{
			if (keeper.kept != "" && i != 2 * floor(i / 2))
			{
				strunzone(keeper.kept);
				keeper.kept = "";
			}
			else
				keeper.kept = strzone(strcat(strpad(200 + i, ftos(i)), "|"));
			i = i + 1;
			keeper = keeper.following;
		}
		i = i + 1;
		round = round + 1;
	}
	sum = i = 0;
	while (first != world)
	{
		keeper = first;
		first = first.following;
		sum = sum + crc16(0, keeper.kept);
		if (i < 12)
			print("SMOKE kept ", ftos(strlen(keeper.kept)), " ", substring(keeper.kept, 0, 5), "\n");
		if (keeper.kept != "")
			strunzone(keeper.kept);
		remove(keeper);
		i = i + 1;
	}
	print("SMOKE kept ", ftos(sum), "\n");
};

// Fills a list of texts, looks for some, sorts it, and writes it to a file and back.
void() lists =
{
	local float list, other, i, file;
	list = buf_create();
	other = buf_create();
	i = 0;
	while (i < 150)
	{
		bufstr_set(list, i * 2, strcat(ftos(crc16(0, ftos(i))), "/", ftos(i)));
		i = i + 1;
	}
	bufstr_free(list, 298);
	i = 0;
	while (i < 5)
	{
		print("SMOKE list ", ftos(bufstr_add(list, strcat("new ", ftos(i)), i > 2)), "\n");
		i = i + 1;
	}
	print("SMOKE list ", ftos(buf_getsize(list)), " ", bufstr_get(list, 5), " ", bufstr_get(list, 6), "\n");
	i = bufstr_find(list, "*/?7", 0, 0);
	while (i >= 0)
	{
		print("SMOKE list ", ftos(i), " ", bufstr_get(list, i), "\n");
		i = bufstr_find(list, "*/?7", 0, i + 1);
	}
	buf_sort(list, 0, 1);
	print("SMOKE list ", ftos(buf_getsize(list)), " ", buf_implode(list, " "), "\n");
	// All texts differ in this many letters. The order of equal ones depends on the C library.
	buf_sort(list, 9, 0);
	file = fopen("smoke-list.txt", 2);
	print("SMOKE list ", ftos(buf_writefile(file, list)), "\n");
	fclose(file);
	print("SMOKE list ", ftos(buf_loadfile("smoke-list.txt", other)), " ", ftos(buf_getsize(other)));
	print(" ", bufstr_get(other, 0), " ", bufstr_get(other, 152), "\n");
	buf_cvarlist(other, "sv_*step*", "sv_step");
	print("SMOKE list ", buf_implode(other, " "), "\n");
	buf_copy(list, other);
	print("SMOKE list ", ftos(buf_getsize(list)), " ", ftos(buf_getsize(other)), "\n");
	buf_del(list);
	buf_del(other);
	print("SMOKE list ", ftos(buf_create()), "\n");
};

void() vectors =
{
	float i;
	vector v;
	for (i = 0; i < 20; i = i + 1)
	{
		v = rndpoint();
		makevectors(v);
		print("SMOKE vectors ", sprintf("%.9v %.9v %.9v ", v_forward, v_right, v_up));
		print(sprintf("%.9v ", vectoangles(v)));
		vectorvectors(v);
		print(sprintf("%.9v %.9v ", v_right, v_up), sprintf("%.9v\n", stov(vtos(v))));
	}
};

void() traces =
{
	float i;
	for (i = 0; i < 400; i = i + 1)
	{
		vector a, b;
		a = rndpoint();
		b = rndpoint();
		if (i < 200)
			traceline(a, b, 1, world);
		else
			tracebox(a, '-16 -16 -24', '16 16 32', b, 1, world);
		print("SMOKE trace ", sprintf("%d %d %.9g %.9v", trace_allsolid, trace_startsolid, trace_fraction, trace_endpos));
		print(sprintf(" %.9v %.9g %s\n", trace_plane_normal, trace_plane_dist, trace_dphittexturename));
	}
};

// How light it is, and from where things may be visible.
void() places =
{
	local entity thing;
	float i;
	thing = spawn();
	for (i = 0; i < 100; i = i + 1)
	{
		setorigin(thing, rndpoint());
		setsize(thing, '-1 -1 -1' * i, '1 1 1' * i);
		print("SMOKE place ", sprintf("%.9v ", getlight(rndpoint())));
		print(sprintf("%.9v ", getlight(rndpoint() * 2)), sprintf("%d\n", checkpvs(rndpoint(), thing)));
	}
	remove(thing);
};

// A second hall: the map itself, turned, as a door would be.
void() turned =
{
	local entity hall;
	hall = spawn();
	hall.classname = "hall";
	hall.movetype = 7; // MOVETYPE_PUSH
	hall.solid = 4; // SOLID_BSP
	setmodel(hall, "maps/smoke.bsp");
	setorigin(hall, '40 -30 25');
	hall.angles = '10 35 5';
	setorigin(hall, hall.origin);
	print("SMOKE turned\n");
	traces();
	hall.angles = '0 90 0';
	setorigin(hall, hall.origin);
	traces();
	remove(hall);
};

// Prints which of the numbered objects are near some places.
void() near =
{
	local float i, count;
	local entity found;
	for (i = 0; i < 12; i = i + 1)
	{
		found = findradius(rndpoint(), 40 + rnd() * 400);
		print("SMOKE near");
		count = 0;
		while (found)
		{
			if (found.number)
				print(" ", ftos(found.number));
			count = count + 1;
			found = found.chain;
		}
		print(sprintf(" of %d\n", count));
	}
};

// Many objects of all sizes, some of them too large for the grid that finds them.
void() crowd =
{
	local float i;
	local entity thing, found;
	for (i = 1; i <= 150; i = i + 1)
	{
		thing = spawn();
		thing.classname = "thing";
		thing.number = i;
		thing.solid = 2; // SOLID_BBOX
		if (i / 30 == floor(i / 30))
			setsize(thing, '-300 -300 -10', '300 300 10');
		else
			setsize(thing, '0 0 0', '1 1 1' * (8 + rnd() * 60));
		setorigin(thing, rndpoint());
	}
	near();
	for (i = 0; i < 40; i = i + 1)
	{
		found = findradius(rndpoint(), 150);
		if (found.number)
		{
			if (i < 20)
				setorigin(found, rndpoint());
			else
				remove(found);
		}
	}
	near();
	for (i = 0; i < 100; i = i + 1)
	{
		traceline(rndpoint(), rndpoint(), 0, world);
		print("SMOKE crowd ", sprintf("%d %.9g\n", trace_ent.number, trace_fraction));
	}
	found = findradius('0 0 0', 100000);
	while (found)
	{
		thing = found.chain;
		if (found.number)
			remove(found);
		found = thing;
	}
	localcmd("sv_areastats\n");
};

// Monsters that walk and fly around the blocks to a goal, which some have as their enemy.
void() monsters =
{
	local entity goal, saved;
	local float i, j, moved, supported;
	saved = self;
	goal = spawn();
	setorigin(goal, '300 200 -250');
	for (i = 0; i < 12; i = i + 1)
	{
		self = spawn();
		self.solid = 3; // SOLID_SLIDEBOX
		if (i == 3 || i == 7)
			setsize(self, '-32 -32 -24', '32 32 40');
		else
			setsize(self, '-16 -16 -24', '16 16 32');
		if (i >= 9)
			self.flags = 1; // FL_FLY
		else
			self.flags = 512; // FL_ONGROUND
		self.yaw_speed = 20 + i * 15;
		self.goalentity = goal;
		if (i > 4)
			self.enemy = goal;
		// The first ones start on top of something, the others on the floor or in the air.
		setorigin(self, rndpoint());
		tracebox(self.origin + '0 0 200', self.mins, self.maxs, self.origin - '0 0 600', 1, self);
		if (i < 9)
			setorigin(self, trace_endpos);
		for (j = 0; j < 60; j = j + 1)
		{
			movetogoal(8 + i);
			if (j / 10 == floor(j / 10))
			{
				moved = walkmove(j * 40, 12);
				supported = checkbottom(self);
				print("SMOKE monster ", sprintf("%d %d %d ", i, moved, supported), sprintf("%.9v %.9g %d\n", self.origin, self.angles_y, self.flags));
			}
		}
		remove(self);
	}
	remove(goal);
	self = saved;
};

// Boxes that are put into the blocks at random, and a door that some are stuck in.
void() stuck =
{
	local entity door, box;
	local float i, result;
	door = spawn();
	door.solid = 4; // SOLID_BSP
	door.movetype = 7; // MOVETYPE_PUSH
	setmodel(door, "maps/smoke.bsp"); // the map itself, a bit further
	setorigin(door, '37 53 11');
	for (i = 0; i < 100; i = i + 1)
	{
		box = spawn();
		box.solid = 2; // SOLID_BBOX
		if (i / 5 == floor(i / 5))
			box.movetype = 33; // MOVETYPE_FLY_WORLDONLY
		if (i / 2 == floor(i / 2))
			setsize(box, '-16 -16 -24', '16 16 32');
		else
			setsize(box, '-4 -4 -4', '4 4 4');
		if (i < 80)
			setorigin(box, rndpoint());
		else
			setorigin(box, '0 0 0' + rndpoint() * 0.05);
		result = nudgeoutofsolid(box);
		print("SMOKE stuck ", sprintf("%d %d %.9v\n", i, result, box.origin));
		remove(box);
	}
	remove(door);
};

entity worm;

// Shoots at a model with bones that is between two of its poses.
void(float first, float second, float part) shoot =
{
	local float i, hits;
	local vector a, b;
	worm.frame = first;
	worm.frame2 = second;
	worm.lerpfrac = part;
	hits = 0;
	for (i = 0; i < 60; i = i + 1)
	{
		a_x = worm.origin_x + rnd() * 160;
		a_y = worm.origin_y + rnd() * 120 - 60;
		a_z = worm.origin_z + 100;
		b_x = worm.origin_x + rnd() * 160;
		b_y = worm.origin_y + rnd() * 120 - 60;
		b_z = worm.origin_z - 100;
		if (i < 40)
			traceline(a, b, 4, world); // MOVE_HITMODEL
		else
			tracebox(a, '-2 -2 -2', '2 2 2', b, 4, world);
		if (trace_ent == worm)
		{
			hits = hits + 1;
			print("SMOKE hit ", sprintf("%.9g %.9v %.9v\n", trace_fraction, trace_endpos, trace_plane_normal));
		}
	}
	print("SMOKE hits ", ftos(hits), "\n");
};

void() worms =
{
	worm = spawn();
	worm.classname = "worm";
	precache_model("progs/worm.iqm");
	setmodel(worm, "progs/worm.iqm");
	worm.solid = 2; // SOLID_BBOX
	setorigin(worm, '-480 -400 170');
	setsize(worm, '-170 -170 -170', '170 170 170');
	shoot(1, 0, 0);
	shoot(2, 0, 0);
	shoot(1, 2, 0.4);
	cvar_set("r_skeletal_use_sse", "0");
	shoot(1, 2, 0.4);
	shoot(2, 1, 0.7);
	cvar_set("r_skeletal_use_sse", "1");
	// Out of the way of the ball, but in sight of the client.
	worm.solid = 0;
	worm.frame = 1;
	worm.frame2 = 0;
	worm.lerpfrac = 0;
	setorigin(worm, worm.origin);
};

// Shows a picture close to where the client is.
entity(string file, float right, float up, float colors) show =
{
	local entity thing;
	thing = spawn();
	precache_model(file);
	setmodel(thing, file);
	setsize(thing, '-20 -20 -20', '20 20 20');
	thing.colormap = colors;
	if (file == "maps/squares.bsp")
		thing.angles = '0 45 0'; // across the view of the client
	setorigin(thing, '-520 -520 235' + '0.7 -0.7 0' * right + '0 0 1' * up);
	return thing;
};

// A label in front of everything. The client may not see its place.
void(string file, float right, float up) turned_label =
{
	local entity thing;
	thing = show(file, right, up, 0);
	thing.effects = 8192; // EF_NODEPTHTEST
};

// Sprites that are turned in all ways. Those of kind 5 and 6 are labels, which stay at the
// edges of the screen if they are out of view.
void() turned_sprites =
{
	local entity thing;
	local float i;
	for (i = 0; i < 9; i = i + 1)
	{
		thing = show(sprintf("progs/turned%d.spr", i), -80 + 19 * i, 40, 0);
		thing.angles = '20 70 30';
	}
	turned_label("progs/turned5.spr", -160, 20);
	turned_label("progs/turned6.spr", 160, -20);
	turned_label("progs/turned5.spr", 10, 75);
	turned_label("progs/turned6.spr", -10, -130);
};

void() pictures =
{
	local entity thing;
	local float i;
	// See-through ones that partly cover each other, so that their order matters. The
	// nearest isn't the first or last.
	for (i = 0; i < 4; i = i + 1)
	{
		thing = show("progs/board.mdl", 60 + 8 * i, 12 - 6 * i, 0);
		thing.alpha = 0.5;
		if (i == 1)
			setorigin(thing, thing.origin - '10 10 0');
		else
			setorigin(thing, thing.origin + '5 5 0' * i);
	}
	show("progs/board.mdl", 0, -55, 0);
	show("progs/board.mdl", 32, -55, 1024 + 5 * 16 + 11); // shirt and pants
	show("progs/sprite.spr", 60, -55, 0);
	show("textures/smoke/sprite.spr", 80, -55, 0);
	show("gfx/picture.spr", 100, -55, 0);
	show("progs/mode1.spr", 0, -80, 0);
	show("progs/mode2.spr", 20, -80, 0);
	show("progs/mode3.spr", 40, -80, 0);
	thing = show("progs/animated.spr", 60, -80, 0);
	thing.frame = 1; // the first one changes all the time
	thing = show("progs/quake2.sp2", 80, -80, 0);
	thing.frame = 1;
	turned_sprites();
	show("maps/squares.bsp", -55, -55, 0);
	thing = show("maps/squares.bsp", -45, -75, 0); // several surfaces to see through
	thing.alpha = 0.5;
};

void() ball_touch =
{
	print("SMOKE touch ", sprintf("%.9v %.9v\n", self.origin, self.velocity));
};

void() ball_think =
{
	frames = frames + 1;
	print("SMOKE ball ", sprintf("%.9v %.9v\n", self.origin, self.velocity));
	self.nextthink = time + 0.1;
	if (frames == 40)
		print("SMOKE done\n");
};

// The client joins once more for each of these. Only it reaches the code that sends
// entities and stats. The first name is wrong, which makes the server list the right
// ones and use QUAKE.
string(float round) protocol_name =
{
	if (round == 1)
		return "nonsense";
	if (round == 2)
		return "QUAKEDP";
	if (round == 3)
		return "NEHAHRAMOVIE";
	if (round == 4)
		return "NEHAHRABJP3";
	if (round == 5)
		return "DP7"; // with a program for the client, see client.qc
	return "";
};

float round; // 0 for the first time

entity exhibits; // the first in a list
.entity next_exhibit;

// Writes itself for the client's program.
float(entity viewer, float changes) send_thing =
{
	local float i;
	if (self.number == 5 || (self.number == 6 && self.frame))
		return 0; // the client shouldn't have it, or not any more
	WriteByte(5, self.number); // MSG_ENTITY
	WriteByte(5, changes & 255);
	WriteCoord(5, self.origin_x);
	for (i = 0; i < 100; i = i + 1)
		WriteByte(5, self.number + self.frame + i);
	return 1;
};

// Is in each message, and counts them. How long they take depends on the computer.
entity counter;
float messages;
float(entity viewer, float changes) count_message =
{
	messages = messages + 1;
	return send_thing(viewer, changes);
};

void() shared_things =
{
	local float i;
	local entity thing;
	precache_model("progs/worm.iqm");
	for (i = 1; i <= 50; i = i + 1)
	{
		thing = spawn();
		thing.number = i;
		setmodel(thing, "progs/worm.iqm");
		setorigin(thing, '-450 -582 124' + (i & 7) * '10 22 -4');
		thing.SendEntity = send_thing;
		thing.next_exhibit = exhibits;
		exhibits = thing;
	}
	counter = spawn();
	counter.number = 100;
	setmodel(counter, "progs/worm.iqm");
	setorigin(counter, '-450 -582 124');
	counter.SendEntity = count_message;
};

// One after the other, so that some of the changes get lost.
void(float which) change_shared_thing =
{
	local entity thing;
	for (thing = exhibits; thing && thing.number != which; thing = thing.next_exhibit)
		;
	thing.frame = 1;
	if (which <= 20)
	{
		setorigin(thing, thing.origin + '1 0 0');
		thing.SendFlags = 9;
	}
	else if (which <= 30)
		thing.SendEntity = __NULL__;
	else if (which <= 40)
		setmodel(thing, ""); // no client sees it any more
	else
		thing.SendFlags = thing.SendFlags | 2;
};

// Tells the client's program to print what it has.
void() ask_for_report =
{
	local entity thing;
	thing = spawn();
	thing.number = 200;
	setmodel(thing, "progs/worm.iqm");
	setorigin(thing, '-450 -582 124');
	thing.SendEntity = send_thing;
};

// Things for the old protocols. The client learns about them when it joins.
void() exhibition =
{
	local float i;
	local entity thing;
	precache_model("progs/worm.iqm");
	for (i = 0; i < 261; i = i + 1)
	{
		thing = spawn(); // so that the last ones have numbers over 255
		if (i < 6)
			thing.number = i + 1;
		else if (i >= 254)
			thing.number = i - 247;
		if (thing.number)
		{
			thing.classname = "exhibit";
			setmodel(thing, "progs/worm.iqm");
			thing.frame = 1;
			setorigin(thing, '-450 -582 124' + thing.number * '10 22 -4');
			if (thing.number == 13)
				setorigin(thing, '-480 -480 230'); // in front of the others
			thing.next_exhibit = exhibits;
			exhibits = thing;
		}
	}
};

// Changes one of them in its own way, which the client gets as the difference.
void(entity thing) rearrange =
{
	local float which;
	which = thing.number;
	if (which == 1)
		return;
	thing.frame = 2;
	if (which == 2)
		thing.alpha = 0.5;
	if (which == 3)
		thing.scale = 0.5;
	if (which == 4)
		thing.colormod = '1 0.3 0.1';
	if (which == 5)
		thing.effects = 512; // EF_FULLBRIGHT
	if (which == 6)
	{
		thing.effects = 32 + 8192; // EF_ADDITIVE and EF_NODEPTHTEST
		thing.alpha = 0.3;
	}
	if (which == 7)
		thing.angles = '30 45 -60';
	if (which == 8)
		setorigin(thing, thing.origin + '-20.5 30.25 -10.125');
	if (which == 9)
	{
		thing.colormap = 1024 + 16 * 4 + 13;
		thing.skin = 3;
	}
	if (which == 10)
	{
		thing.glow_size = 200;
		thing.glow_color = 100;
	}
	if (which == 11)
	{
		thing.glow_trail = 1;
		thing.effects = 4096; // EF_NOSHADOW
	}
	if (which == 12)
	{
		thing.movetype = 4; // MOVETYPE_STEP, which is a flag
		thing.angles_y = 100;
	}
	if (which == 13)
		setmodel(thing, ""); // it disappears
};

// The engine runs several frames of the server for each picture if it is slow, and a system can
// show pictures later than they are drawn. So wait until some were drawn since the last change.
void(string name) screenshot =
{
	localcmd("wait; wait; wait; wait; screenshot ", name, ".tga\n");
};

void(float next) begin_round =
{
	if (next == 5)
		localcmd("csqc_progname client.dat\n");
	localcmd("scratch1 ", ftos(next), "; sv_protocolname ", protocol_name(next), "; map smoke\n");
};

void() worldspawn =
{
	entity ball;
	round = cvar("scratch1");
	if (round)
	{
		print("SMOKE round ", ftos(round), "\n");
		total_monsters = 300;
		if (round == 5)
			shared_things();
		else
			exhibition();
		return;
	}
	print("SMOKE map ", mapname, "\n");
	if (mapname == "flooded")
		return; // only for sounds, see smoke.py
	hashes();
	infostrings();
	files();
	texts();
	keep();
	lists();
	cvar_set("utf8_enable", "1");
	texts();
	cvar_set("utf8_enable", "0");
	vectors();
	traces();
	places();
	turned();
	crowd();
	monsters();
	stuck();
	worms();
	pictures();
	ball = spawn();
	ball.classname = "ball";
	ball.movetype = 10; // MOVETYPE_BOUNCE
	ball.solid = 2; // SOLID_BBOX
	setsize(ball, '-8 -8 -8', '8 8 8');
	setorigin(ball, '10 20 100');
	ball.velocity = '310 170 50';
	ball.touch = ball_touch;
	ball.think = ball_think;
	ball.nextthink = time + 0.1;
};

void() StartFrame = {};

// Entities of the map "flooded". There is no function for the third one.
void() smoke_thing =
{
	print("SMOKE thing ", ftos(self.angles_y), " ", vtos(self.origin), " ", self.message, "\n");
};
void() smoke_gone = { remove(self); };

// Everything below only runs when a client joins: it looks across the map from
// a corner, takes a screenshot once the ball is done, and quits.

float shot, exploded;

void() SetNewParms = {};
void() SetChangeParms = {};
void() ClientConnect = {};
void() ClientDisconnect = {};
void() ClientKill = {};
void() PlayerPreThink = {};

void() PutClientInServer =
{
	self.classname = "player";
	self.health = 100;
	self.movetype = 0; // MOVETYPE_NONE
	self.solid = 0; // SOLID_NOT
	setsize(self, '-16 -16 -24', '16 16 32');
	setorigin(self, '-590 -590 270');
	self.angles = '20 45 0';
	self.fixangle = 1;
	if (mapname == "flooded")
		localcmd("defer 1 \"exec sound.cfg\"\n");
};

// Something for each message in the last round.
float step;
void() next_step =
{
	// The client may keep this one if it isn't told that it's gone, see KNOWN_BUGS.md.
	if (step == 3)
		change_shared_thing(6);
	// From now on, messages get lost, but in the end the client has to know everything else.
	if (step == 10)
		localcmd("cl_netpacketloss_send 20; cl_netpacketloss_receive 20\n");
	if (step > 20 && step <= 70 && step != 26)
		change_shared_thing(step - 20);
	if (step == 130)
		ask_for_report();
};

// What the player does in the later rounds.
void() later_round =
{
	local entity thing;
	shot = shot + 1;
	if (round == 5)
	{
		if (shot == 1)
			localcmd("scr_refresh 0\n"); // so that this takes less time
		counter.SendFlags = 1; // to be in the next message
		for (; step < messages; step = step + 1)
			next_step();
		return; // the client quits after its report
	}
	if (shot == 3)
	{
		total_monsters = 300 + round; // the client gets this as a stat
		// How many entities the player sees shouldn't depend on random traces.
		localcmd("status; developer_networkentities 2; sv_cullentities_trace 0; sv_cullentities_stats 1\n");
		for (thing = exhibits; thing; thing = thing.next_exhibit)
			rearrange(thing);
	}
	// There are several of these for each picture that the client draws.
	if (shot == 35)
		screenshot(protocol_name(round));
	if (shot == 50)
	{
		localcmd("developer_networkentities 0; sv_cullentities_stats 0\n");
		if (protocol_name(round + 1) != "")
			begin_round(round + 1);
		else
			localcmd("quit\n");
	}
};

// A beam between two places. It disappears soon, so this has to be done again and again.
void(float which, vector a, vector b) lightning =
{
	WriteByte(0, 23); // MSG_BROADCAST, svc_temp_entity
	WriteByte(0, 5); // TE_LIGHTNING1
	WriteShort(0, which); // the entity that it belongs to, which can only have one
	WriteCoord(0, a_x);
	WriteCoord(0, a_y);
	WriteCoord(0, a_z);
	WriteCoord(0, b_x);
	WriteCoord(0, b_y);
	WriteCoord(0, b_z);
};

void() PlayerPostThink =
{
	if (mapname == "flooded")
	{
		// The player of a saved game, not a new one.
		if (self.health == 77 && !shot)
		{
			shot = 1;
			print("SMOKE loaded ", sprintf("%.9v %.9g %s\n", self.origin, total_monsters, world.message));
			localcmd("quit\n");
		}
		return;
	}
	if (round)
	{
		later_round();
		return;
	}
	if (frames >= 10 && !exploded)
	{
		exploded = 1;
		WriteByte(0, 23); // MSG_BROADCAST, svc_temp_entity
		WriteByte(0, 3); // TE_EXPLOSION
		WriteCoord(0, -250);
		WriteCoord(0, -250);
		WriteCoord(0, 120);
	}
	if (exploded)
	{
		// The client makes the texture for the first one, when the random sequence is known.
		lightning(1000, '-420 -520 260', '-520 -420 200');
		lightning(1001, '-350 -500 210', '-150 -100 150');
	}
	if (frames < 40)
		return;
	shot = shot + 1;
	if (shot == 1)
		centerprint(self, "^1Text ^x0F8on^7 screen");
	if (shot == 10)
		screenshot("smoke");
	if (shot == 12)
		localcmd("loadsky dawn; r_skeletal_use_sse 0; r_shadow_realtime_world_compileportalculling 1; r_editlights_reload\n");
	if (shot == 24)
		screenshot("portals");
	if (shot == 26)
		localcmd("r_speeds_graph 0\n");
	if (shot == 36)
		begin_round(1);
};

// Commands of run_programs in smoke.py, with `sv_cmd`.
float(float n) fibonacci =
{
	if (n < 2)
		return n;
	return fibonacci(n - 1) + fibonacci(n - 2);
};

vector(float rounds) turn_vectors =
{
	local vector a, b;
	local float i;
	a = '1 0.5 -2';
	b = '0.25 3 1';
	for (i = 0; i < rounds; i = i + 1)
	{
		a = a * 0.5 + b;
		b_x = b * a;
		b = (b - a * 0.25) * (1 / (1 + vlen(b)));
		if (a_y > 2 && !(b_z < 0))
			a_z = i & 7 | 16;
	}
	return a + b;
};

float(float n) recurse_forever =
{
	return recurse_forever(n + 1) + 1;
};

void() loop_forever =
{
	local float i;
	while (i != -1)
		i = i + 1;
};

void(entity e) write_to_world =
{
	e.frame = 5;
	e.origin = '1 2 3';
};

// Makes a text and entities that nothing knows afterwards, except for one of them.
void() forget =
{
	local entity known, thing;
	strzone("a forgotten text");
	known = spawn();
	known.classname = "known";
	known.nextthink = time + 1000;
	known.think = forget;
	known.enemy = spawn();
	thing = spawn();
	thing.classname = "forgotten";
	thing.message = strzone("a text of something forgotten");
	thing = spawn();
	thing.classname = "ignored";
};

void(string command) GameCommand =
{
	local float zero;
	if (command == "calculate")
		print("CALCULATED ", ftos(fibonacci(15)), " ", vtos(turn_vectors(9)), "\n");
	else if (command == "divide")
		print("CALCULATED ", ftos(5 / zero), " ", ftos(-1 / zero), "\n");
	else if (command == "world")
		write_to_world(world);
	else if (command == "recursion")
		recurse_forever(0);
	else if (command == "loop")
		loop_forever();
	else if (command == "forget")
		forget();
	else
		print("CALCULATED nothing: ", command, "\n");
};
