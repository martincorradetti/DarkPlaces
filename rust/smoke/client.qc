// Client program for the engine smoke test (see smoke.py): keeps what the server's program
// sends for each thing in the last round. When the thing 200 comes, prints it, traces through
// the client's world, and quits.

entity self;
float time;
float trace_allsolid, trace_startsolid, trace_fraction, trace_networkentity;
vector trace_endpos, trace_plane_normal;
entity trace_ent;
entity world;
string mapname;
float coop, deathmatch, player_localnum, player_localentnum;
void end_sys_globals;
.float modelindex;
.vector absmin, absmax;
.float movetype, solid;
.vector origin, angles, avelocity;
.string model, message;
.vector mins, maxs, size;
.entity owner;
.float flags, clipgroup, dphitcontentsmask;
void end_sys_fields;

void(entity e, vector o) setorigin = #2;
void(entity e, string m) setmodel = #3;
void(entity e, vector lo, vector hi) setsize = #4;
entity() spawn = #14;
void(entity e) remove = #15;
void(vector a, vector b, float nomonsters, entity ignore) traceline = #16;
float(vector place) pointcontents = #41;
void(vector a, vector lo, vector hi, vector b, float nomonsters, entity ignore) tracebox = #90;
void(string command, ...) localcmd = #46;
void(string s, ...) print = #339;
float() ReadByte = #360;
float() ReadCoord = #364;
float(float f) floor = #37;
string(string format, ...) sprintf = #627;

.entity next;
.float number, place, sum;
entity things;
float removed;

entity(float n) find_thing =
{
	local entity thing;
	for (thing = things; thing; thing = thing.next)
		if (thing.number == n)
			return thing;
	return things;
};

void() report =
{
	local float n;
	local entity thing;
	for (n = 1; n <= 50; n = n + 1)
	{
		thing = find_thing(n);
		if (thing.number == n)
			print("SMOKE shared ", sprintf("%d %.9g %d\n", n, thing.place, thing.sum));
	}
	print("SMOKE shared, removed ", sprintf("%d\n", removed));
};

float seed;
float() rnd =
{
	seed = seed * 421 + 1663;
	seed = seed - 7875 * floor(seed / 7875);
	return seed / 7875;
};

vector(vector range) place_in =
{
	local vector v;
	v_x = (rnd() * 2 - 1) * range_x;
	v_y = (rnd() * 2 - 1) * range_y;
	v_z = (rnd() * 2 - 1) * range_z;
	return v;
};

.float obstacle;

// Boxes, corpses, monsters and copies of the map, and traces of all kinds between them.
void() trace_world =
{
	local entity first, last, e;
	local float i, kind;
	local vector a, b;
	seed = 77;
	first = last = spawn();
	for (i = 1; i <= 40; i = i + 1)
	{
		if (i > 1)
			last = last.next = spawn();
		last.obstacle = i;
		last.solid = i - floor(i / 6) * 6; // everything from SOLID_NOT to SOLID_CORPSE
		if (last.solid == 4)
		{
			setmodel(last, "maps/smoke.bsp");
			last.angles = place_in('20 180 20');
			if (i > 20)
				last.avelocity = '0 50 0';
		}
		else
			setsize(last, '-1 -1 -1' * rnd() * 60, '1 1 1' * rnd() * 60);
		if (i == 7)
			last.dphitcontentsmask = 32; // only bodies
		if (last.solid == 3 && i > 20)
			last.flags = 32; // FL_MONSTER
		if (i > 30)
			last.owner = first;
		if (i > 25)
			last.clipgroup = floor(i / 3);
		setorigin(last, place_in('500 500 250'));
		if (last.solid != 4 || i < 12)
			print("SMOKE client box ", sprintf("%d %.9v %.9v\n", i, last.absmin, last.absmax));
	}
	e = first;
	for (i = 0; i < 300; i = i + 1)
	{
		a = place_in('600 600 300');
		b = place_in('600 600 300');
		kind = i - floor(i / 5) * 5; // MOVE_NORMAL to MOVE_HITMODEL
		if (i < 100)
			traceline(a, b, kind, e);
		else if (i < 120)
			traceline(a, a, kind, e);
		else
			tracebox(a, '-16 -16 -24', '16 16 32', b, kind, e);
		print("SMOKE client trace ", sprintf("%d %d %.9g %.9v", trace_allsolid, trace_startsolid, trace_fraction, trace_endpos));
		print(sprintf(" %.9v %d %d %d\n", trace_plane_normal, trace_ent.obstacle, trace_networkentity, pointcontents(a)));
		e = e.next;
		if (!e)
			e = first;
	}
};

void(float is_new) CSQC_Ent_Update =
{
	local float i;
	self.number = ReadByte();
	ReadByte(); // how often and with which changes it comes depends on what got lost
	self.place = ReadCoord();
	self.sum = 0;
	for (i = 0; i < 100; i = i + 1)
		self.sum = self.sum + ReadByte();
	if (is_new)
	{
		self.next = things;
		things = self;
	}
	if (self.number == 200)
	{
		report();
		trace_world();
		localcmd("quit\n");
	}
};

void() CSQC_Ent_Remove =
{
	local entity thing;
	removed = removed + 1;
	if (things == self)
		things = self.next;
	for (thing = things; thing; thing = thing.next)
		if (thing.next == self)
			thing.next = self.next;
	remove(self);
};

void(float version, string name, float number_of_version) CSQC_Init =
{
	print("SMOKE client ", sprintf("%d %s %d, %s, %s, ", version, name, number_of_version, mapname, world.message));
	print(sprintf("%s %.9v %.9v %d %d, ", world.model, world.absmin, world.absmax, world.solid, world.modelindex));
	print(sprintf("%d %d, %d %d\n", coop, deathmatch, player_localnum, player_localentnum));
};
void(float width, float height, float menu_shown) CSQC_DrawHud = {};
void() CSQC_Shutdown = {};
float(float kind, float x, float y) CSQC_InputEvent = { return 0; };
float(string command) CSQC_ConsoleCommand = { return 0; };
