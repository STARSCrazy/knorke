#ifndef KNORKE_NAV_H
#define KNORKE_NAV_H

/* Knorke navigation C interface (knorke_nav.dll / libknorke_nav.so), ADR 0035.
 *
 * A subset of the Sagax C interface (sagax.h, SX_API_VERSION 16) with the same
 * names, structs and numbers: path search on square and hex grids with levels
 * (sx_nav), utility decisions (sx_decider) and, since version 17, world memory
 * (sx_knowledge, sx_outbox, sx_route, sx_timers, the value structs
 * sx_progress, sx_interval, sx_alertness, and sx_sine, sx_points_around,
 * sx_sweep_heading). A host written for sagax.h that uses only these functions
 * swaps the library and this header. Everything else of sagax.h (flow fields,
 * D* Lite, formations, sx_grid, perception, sx_inbox, sx_areas, sx_machine,
 * goal guess, crews, squads, missions, ...) is not here.
 *
 * Versions: 16 = path search and decisions (as Sagax 16). 17 = the memory
 * blocks above, plus two Knorke additions that sagax.h does not have:
 * SX_ROUTE_CLOSER and sx_alert_config.decay_every (appended, so the struct is
 * 4 bytes longer than Sagax's). 18 = decisions in more detail:
 * sx_decider_add_weighted and sx_decider_set_combine (as Sagax 5, plus the
 * Knorke groups SX_APPLY_MAX(n) and SX_APPLY_OR(n)), the end of an action and
 * the runner-up (sx_decider_last, sx_decider_set_trace_changes and the CHANGED
 * trace record; sx_decide_trace grew from 36 to 52 bytes, the new fields are
 * appended), the leash (sx_middle, sx_leash), the meeting point
 * (sx_rendezvous_*) and connected parts of a map (sx_components_*, a quick
 * "surely unreachable"). Nothing of version 17
 * changed; a host built against 17 keeps working.
 *
 * The game keeps its map; the library asks it through callbacks (sx_map). All
 * numbers are integers.
 *
 * Conventions:
 *   - Every handle has sx_<name>_new and sx_<name>_free.
 *   - Errors are negative and only the SX_ERROR_* constants (a null pointer,
 *     a number out of range, ...). How a search ended is in sx_result.status,
 *     never in the return value.
 *   - Enum parameters (SX_GRID_*, SX_OUT_*, ...) are uint32_t.
 *   - Lists of a way always begin with the start and end at the last cell.
 *
 * Memory: sx_nav_new reserves the search for rules.node_capacity cells. The
 * first search on a handle allocates a few small buffers (its goal list);
 * after that a search within the capacity, with no more goals than before,
 * allocates nothing. The same holds for sx_decider_decide after its first
 * call with as many candidates.
 * Threads: one handle per thread; callbacks run on the calling thread, inside
 * the call, and must not call back into the same handle.
 * Determinism: the same calls with the same callback answers give the same
 * results on every machine. The library uses no global random numbers.
 * Time (memory blocks): now, seen_at, since, last are the host's uint32_t ticks
 * (e.g. a frame counter). Inside, ages are 64 bit and saturating: a time stamp
 * later than now counts as age 0. Sagax subtracted with wrap-around in 32 bit.
 * Both give the same results while every stamp passed is at most now, i.e.
 * until the host's counter wraps after 2^32 ticks (at 17 per second about
 * 8 years); after a wrap, stamps from before it read as "just now" here.
 * Memory blocks allocate only in sx_*_new; every other call allocates
 * nothing (sx_route included). */

#include <stdint.h>

#ifdef __cplusplus
extern "C" {
#endif

/* 18: version 16 of Sagax (path search, decisions) plus the memory blocks
 * (17) and the decision details and leash (18) below; only the functions in
 * this header are there. */
#define SX_API_VERSION 20

typedef struct sx_point {
	int32_t x, y, level;
} sx_point;

/* ---- the game's map ------------------------------------------------------ */

/* Can a walker go from cell x, y on level into the neighbour x + dx, y + dy
 * (dx, dy in -1..1)? Return the level he arrives on (>= 0), or -1.
 * Hex grids: dx, dy is the offset of one of the six neighbour cells (which
 * pairs occur depends on the row or column, see SX_GRID_HEX_*). */
typedef int32_t (*sx_step_fn)(void *context, int32_t x, int32_t y, int32_t level, int32_t dx, int32_t dy);

/* Extra cost of the move from (x, y, level) to (to_x, to_y, to_level), on top
 * of the rules' step cost (danger, rough ground). Return -1 to forbid it. */
typedef int32_t (*sx_move_cost_fn)(void *context, int32_t x, int32_t y, int32_t level,
	int32_t to_x, int32_t to_y, int32_t to_level);

/* Optional: every neighbour of one cell in one call, as step (or start_step
 * if from_start is 1) would answer. offsets holds count pairs dx, dy; write
 * levels[i] for pair i (-1: no). Saves calls only; answers must match step. */
typedef void (*sx_steps_fn)(void *context, int32_t x, int32_t y, int32_t level, int32_t from_start,
	int32_t count, const int32_t *offsets, int32_t *levels);

typedef struct sx_map {
	sx_step_fn step;            /* required */
	sx_step_fn start_step;      /* moves off the start cell (walker not in the
	                             * middle of it); 0: step. With it, turning and
	                             * smoothed lists keep the first cell after the
	                             * start. */
	sx_move_cost_fn move_cost;  /* 0: no extra costs */
	sx_steps_fn steps;          /* 0: ask step for each neighbour */
	void *context;              /* passed to all callbacks */
} sx_map;

/* ---- rules --------------------------------------------------------------- */

#define SX_GRID_SQUARE      0
#define SX_GRID_HEX_ODD_R   1   /* pointy top, odd rows shifted right */
#define SX_GRID_HEX_EVEN_R  2   /* pointy top, even rows shifted right */
#define SX_GRID_HEX_ODD_Q   3   /* flat top, odd columns shifted down */
#define SX_GRID_HEX_EVEN_Q  4   /* flat top, even columns shifted down */

#define SX_FOUR_WAYS    1u  /* square: only straight moves */
#define SX_CUT_CORNERS  2u  /* square: diagonal past a blocked side neighbour */

typedef struct sx_rules {
	uint32_t grid;              /* SX_GRID_* */
	uint32_t flags;             /* SX_FOUR_WAYS, SX_CUT_CORNERS (square only) */
	int32_t cost_straight;      /* > 0, e.g. 10 or 256; hex: every step */
	int32_t cost_diagonal;      /* square: > 0, e.g. 14 or 362; hex: ignored */
	int32_t node_capacity;      /* > 0: cells one search may touch, e.g. 32768 */
	int32_t smooth_max_extra;   /* smoothing may cross cells whose move_cost is
	                             * at most this (0: only cells without extra) */
} sx_rules;

/* Ready-made costs. There is no default: every game picks one. */
#define SX_PRESET_OCTILE    1u  /* straight 10, diagonal 14 (hex: every step 10) */
#define SX_PRESET_TABLETOP  2u  /* straight 1, diagonal 1 (hex: every step 1) */

/* Fills out with rules for grid (SX_GRID_*) and the costs of preset
 * (SX_PRESET_*; 0 is no preset): flags 0, node_capacity 32768,
 * smooth_max_extra 0. Returns 0, or SX_ERROR_ARGUMENT for an unknown grid or
 * preset or a null out. */
int32_t sx_rules_default(uint32_t grid, uint32_t preset, sx_rules *out);

/* ---- results ------------------------------------------------------------- */

#define SX_IDLE         0   /* no search yet */
#define SX_RUNNING      1   /* budget used up; the best way so far is written
                             * (this subset has no _continue: search again) */
#define SX_FOUND        2   /* the goal was reached */
#define SX_PARTIAL      3   /* goal unreachable; way to the closest cell */
#define SX_UNREACHABLE  4   /* goal unreachable, nothing closer than the start */
#define SX_DONE         5   /* area complete (not used by this subset) */

typedef struct sx_result {
	int32_t status;             /* SX_IDLE ... SX_DONE */
	int32_t cells;              /* cells of the whole way (start included),
	                             * also when fewer were written */
	int32_t cost;               /* cost of the way */
	int32_t expanded;           /* cells expanded since the search began */
	int32_t node_limit_hit;     /* 1: node_capacity was too small */
} sx_result;

/* How a way is written. */
#define SX_OUT_CELLS   0   /* every cell */
#define SX_OUT_TURNS   1   /* start, each cell where direction or level
                            * changes, last cell: straight between them */
#define SX_OUT_SMOOTH  2   /* start, corners of straight lines at any angle,
                            * last cell; lines only cross cells the walker can
                            * step into on the same level (see
                            * smooth_max_extra), so they never cut walls */

#define SX_ANY_LEVEL  (-1)  /* goal level: any */

#define SX_ERROR_ARGUMENT  (-1) /* a pointer is 0 or a number is out of range */
#define SX_ERROR_INTERNAL  (-2) /* a bug in the library; please report */

/* budget: cells to expand at most in this call; 0 = unlimited. */

uint32_t sx_api_version(void);

/* ---- sx_nav: paths -------------------------------------------------------- */

typedef struct sx_nav sx_nav;

/* 0 if the rules are invalid. */
sx_nav *sx_nav_new(const sx_rules *rules);
void sx_nav_free(sx_nav *nav);

/* Searches a way from start to the cheapest of goal_count goals (a goal
 * level may be SX_ANY_LEVEL) and writes it as output into points: points[0]
 * is the start, max_points counts it. Returns how many points were written.
 * Several goals, e.g. every exit of a map, cost one search. If no goal can
 * be reached the way leads to the reachable cell closest to one (SX_PARTIAL;
 * with more than 16 goals that guess is lost). On SX_RUNNING the best way so
 * far is written. result may be 0. */
int32_t sx_nav_find_path(sx_nav *nav, const sx_map *map, sx_point start,
	const sx_point *goals, int32_t goal_count,
	int32_t budget, uint32_t output, sx_point *points, int32_t max_points, sx_result *result);

/* ---- sx_components: a quick, sure "unreachable" (since version 18) ------- */

/* The connected parts of a box of width x height cells on levels levels
 * (x 0..width-1, y 0..height-1, level 0..levels-1), labelled once by every
 * move of the map, in either direction (union-find). Two cells in different
 * parts: no way joins them, without a search. The same part only means
 * "maybe": one-way moves can still block the way, the search tells. Build at
 * load and after the map changed for good (door opened, wall blown away);
 * passing figures and danger costs belong out of the map given to build. A
 * move that leaves the box is ignored, so the box must hold every cell a
 * walker can enter. Not part of any snapshot: it is derived from the map. */
typedef struct sx_components sx_components;

/* 0 if a size is below 1 or the box has more than 2^32 - 1 cells. Reserves
 * 4 bytes per cell; nothing else allocates. */
sx_components *sx_components_new(int32_t width, int32_t height, int32_t levels);
void sx_components_free(sx_components *c);
/* Label the parts by the moves of map under rules (grid, flags and costs;
 * node_capacity and smooth_max_extra are not used). A move that move_cost
 * forbids counts as missing. Moves out of a cell nobody can enter (a wall
 * cell) are left out, so a wall really splits. Asks every cell's moves twice.
 * Returns 0 or SX_ERROR_ARGUMENT. */
int32_t sx_components_build(sx_components *c, const sx_rules *rules, const sx_map *map);
/* 0 if to surely cannot be reached from from (different parts, to cannot be
 * entered, or a cell outside the box), 1 if it may (also from a cell nobody
 * can enter). to.level SX_ANY_LEVEL: any level. */
int32_t sx_components_may_reach(sx_components *c, sx_point from, sx_point to);
/* The part of cell (cells of one part have the same number), or
 * SX_ERROR_ARGUMENT for a cell outside the box. */
int64_t sx_components_part(sx_components *c, sx_point cell);

/* ---- decisions ------------------------------------------------------------ */

/* Utility AI: score every pair of option and target, choose one. All
 * integer: 0..1 is 0..SX_ONE. Same inputs and seed give the same choice on
 * every machine. No global random numbers; the seed comes from the game.
 * Equal scores: the smaller candidate index wins. */
#define SX_ONE 65535u

/* t = (input - min) / (max - min) clamped to 0..1 (max <= min: 1 if
 * input >= max, else 0). */
#define SX_CURVE_LINEAR            0   /* t */
#define SX_CURVE_INVERSE           1   /* 1 - t */
#define SX_CURVE_QUADRATIC         2   /* t * t */
#define SX_CURVE_INVERSE_QUADRATIC 3   /* (1 - t) * (1 - t) */
#define SX_CURVE_STEP              4   /* 1 if input >= min */
#define SX_CURVE_INVERSE_STEP      5   /* 1 if input < min */
#define SX_CURVE_S_CURVE           6   /* 3t^2 - 2t^3: soft threshold */
#define SX_CURVE_INVERSE_S_CURVE   7   /* 1 - s-curve */
#define SX_CURVE_ROOT              8   /* sqrt(t): early values already count */
#define SX_CURVE_CUBIC             9   /* t^3: only the top counts */

#define SX_PICK_BEST     0   /* highest score */
#define SX_PICK_WEIGHTED 1   /* among the top best, by chance in proportion to score */
#define SX_PICK_UNIFORM  2   /* among the top best, each equally likely */

typedef struct sx_decider sx_decider;

typedef struct sx_consideration {
	uint32_t input;             /* index into the candidate's row of inputs */
	uint32_t curve;             /* SX_CURVE_* */
	int32_t min, max;
} sx_consideration;

typedef struct sx_candidate {
	uint32_t option;            /* from sx_decider_add_option */
	uint32_t target;            /* the game's own number, carried along */
} sx_candidate;

typedef struct sx_choice {
	int32_t candidate;          /* index, -1 for none */
	uint32_t score;
} sx_choice;

sx_decider *sx_decider_new(void);
void sx_decider_free(sx_decider *decider);
/* weight: SX_ONE = 1.0, more allowed. Returns the option number (0, 1, ...). */
int32_t sx_decider_add_option(sx_decider *decider, uint32_t weight);
/* The factors of an option are multiplied (0 rules out), compensated for
 * their number, then times the weight. Returns 0. */
int32_t sx_decider_add_consideration(sx_decider *decider, uint32_t option,
                                     const sx_consideration *consideration);
/* inputs: one row of stride raw numbers per candidate. pick: SX_PICK_*,
 * top: how many of the best take part (0 all). scores (count, or 0) gets
 * every score. Returns 1 if chosen, 0 if every score is 0,
 * SX_ERROR_ARGUMENT for bad arguments (also an option or input that does
 * not exist). */
int32_t sx_decider_decide(sx_decider *decider, const sx_candidate *candidates,
                          int32_t count, const int32_t *inputs, int32_t stride,
                          uint32_t pick, uint32_t top, uint64_t seed,
                          uint32_t *scores, sx_choice *choice);

/* What a decision did (sx_decider_set_trace): per candidate its factors and
 * its score, then RANKED when the ranks are mixed, then the winner. Fields
 * that do not apply to the kind are 0. */
#define SX_DECIDE_TRACE_FACTOR 1   /* consideration of candidate read input, gave value */
#define SX_DECIDE_TRACE_SCORED 2   /* candidate scored score; product before the weight;
                                    * cooled 1 if a cooldown forced the score to 0 */
#define SX_DECIDE_TRACE_CHOSEN 3   /* candidate won with score */
#define SX_DECIDE_TRACE_RANKED 4   /* mixed ranks: only candidates of rank take part */
#define SX_DECIDE_TRACE_CHANGED 5  /* version 18, only after sx_decider_set_trace_changes:
                                    * the action before (previous) ends; last record of
                                    * the decision. candidate is the winner (-1 for none),
                                    * rank its rank, change SX_CHANGE_*, second and
                                    * second_score the runner-up of that rank (-1, 0 for
                                    * none). Also when only the target changes. */

typedef struct sx_decide_trace {
	uint32_t kind;              /* SX_DECIDE_TRACE_* */
	int32_t candidate;          /* FACTOR, SCORED, CHOSEN */
	int32_t consideration;      /* FACTOR */
	int32_t input;              /* FACTOR: the raw input */
	uint32_t value;             /* FACTOR: the factor after its pull */
	uint32_t score;             /* SCORED, CHOSEN */
	uint32_t product;           /* SCORED */
	uint32_t rank;              /* RANKED */
	uint8_t cooled;             /* SCORED */
	/* version 18, appended (offsets 33, 34, 36, 40, 44): */
	uint8_t change;             /* CHANGED: SX_CHANGE_* */
	uint8_t has_previous;       /* CHANGED: 1 */
	int32_t second;             /* CHANGED: runner-up, -1 for none */
	uint32_t second_score;      /* CHANGED */
	sx_candidate previous;      /* CHANGED: the action that ends */
} sx_decide_trace;              /* 52 bytes (36 up to version 17) */

/* Only candidates of the highest rank that still scores above 0 are chosen
 * from (e.g. 2 emergency, 1 combat, 0 idle). Default 0. */
int32_t sx_decider_set_rank(sx_decider *decider, uint32_t option, uint32_t rank);
/* The action going on now scores times (1 + bonus / SX_ONE); null for none. */
int32_t sx_decider_set_current(sx_decider *decider, const sx_candidate *current, uint32_t bonus);

/* trace gets every record of the following sx_decider_decide calls, with
 * context, synchronously on the calling thread; the record is valid only
 * during the callback. NULL turns it off (the default). trace must not call
 * any function on the same decider. Returns 0. */
typedef void (*sx_decide_trace_fn)(void *context, const sx_decide_trace *trace);
int32_t sx_decider_set_trace(sx_decider *decider, sx_decide_trace_fn trace, void *context);

/* ---- decisions in more detail (since version 18) ------------------------- */

/* How the factors of an option are put together (as Sagax 5). */
#define SX_COMBINE_PRODUCT        0   /* default: multiply, compensated for their number */
#define SX_COMBINE_GEOMETRIC_MEAN 1   /* 3 x 0.95 stays 0.95; a 0 still rules out */
#define SX_COMBINE_MINIMUM        2   /* the weakest factor decides */
#define SX_COMBINE_AVERAGE        3   /* factors make up for each other; 0 does not rule out */
#define SX_COMBINE_MEDIAN         4   /* single outliers do not count */
#define SX_COMBINE_MAXIMUM        5   /* the strongest factor decides: an "or" of the option */

/* Where a factor goes. The groups (Knorke) are an "or" inside an option:
 * "near the squad and (has a gun or can pick one up)" is one COMBINE factor
 * and two factors in one group. The members of a group are put together
 * first; the group then counts as one factor of the option's combine. n is
 * 0..255; MAX(1) and OR(1) are two different groups. */
#define SX_APPLY_COMBINE  0   /* goes into the combine */
#define SX_APPLY_MULTIPLY 1   /* multiplied onto the result afterwards: a true factor */
#define SX_APPLY_MAX(n)   (0x100u + (uint32_t)(n))  /* group n: its strongest member */
#define SX_APPLY_OR(n)    (0x200u + (uint32_t)(n))  /* group n: 1 - (1 - a)(1 - b)...: each
                                                     * further reason adds a little */

/* pull: how much the factor counts; v becomes 1 - pull * (1 - v), at least 0.
 * SX_ONE as it is, less gentle, more strict, 0 off. apply: SX_APPLY_*.
 * Returns 0, or SX_ERROR_ARGUMENT (also for an unknown curve or apply or an
 * option that does not exist). */
int32_t sx_decider_add_weighted(sx_decider *decider, uint32_t option,
                                const sx_consideration *consideration,
                                uint32_t pull, uint32_t apply);
/* option SX_ALL_OPTIONS: for every option (default SX_COMBINE_PRODUCT);
 * otherwise that option only, combine SX_COMBINE_FOLLOW to follow the decider
 * again. Returns 0 or SX_ERROR_ARGUMENT. */
#define SX_ALL_OPTIONS 0xFFFFFFFFu
#define SX_COMBINE_FOLLOW 0xFFFFFFFFu
int32_t sx_decider_set_combine(sx_decider *decider, uint32_t option, uint32_t combine);

/* How a decision relates to the action before it: the candidate given to
 * sx_decider_set_current (with or without a bonus). ENDED = OTHER_OPTION,
 * OTHER_TARGET or STOPPED: the game cleans up after the action before (stops
 * a walk it started, frees a reserved item). Give the action going on to
 * sx_decider_set_current before every decision (bonus 0 is fine), also when
 * it is no longer among the candidates; with null its end reads as STARTED.
 * Targets are compared by number: they must stay the same from one call to
 * the next (an id, not a list index) for OTHER_TARGET to mean anything. */
#define SX_CHANGE_IDLE         0   /* nothing before, nothing chosen */
#define SX_CHANGE_KEPT         1   /* the action before was chosen again */
#define SX_CHANGE_STARTED      2   /* nothing before, something chosen */
#define SX_CHANGE_OTHER_OPTION 3   /* another option: the action before ends */
#define SX_CHANGE_OTHER_TARGET 4   /* same option, other target: it ends */
#define SX_CHANGE_STOPPED      5   /* every score 0: it ends, nothing follows */

typedef struct sx_decision {
	uint32_t change;            /* SX_CHANGE_* */
	int32_t candidate;          /* index of the winner, -1 for none */
	uint32_t score;
	int32_t second;             /* runner-up among the winner's rank (the
	                             * candidates that took part), -1 for none;
	                             * equal scores: the smaller index */
	uint32_t second_score;
	uint32_t rank;              /* rank of the winner (0 for none) */
	sx_candidate previous;      /* the action before, if has_previous */
	uint8_t has_previous;
} sx_decision;                  /* 36 bytes */

/* What the last successful sx_decider_decide on this handle found; before the
 * first one change is SX_CHANGE_IDLE and candidate -1. A decider shared by
 * several characters (set_current per call) answers for the last call.
 * Returns 0, or SX_ERROR_ARGUMENT for a null pointer. */
int32_t sx_decider_last(sx_decider *decider, sx_decision *out);
/* on 1: the trace also gets SX_DECIDE_TRACE_CHANGED records; 0 (the default):
 * not, so a trace written for version 17 sees only the kinds it knows.
 * Returns 0. */
int32_t sx_decider_set_trace_changes(sx_decider *decider, uint32_t on);

/* ---- world memory (since version 17) ------------------------------------- */

typedef struct sx_knowledge sx_knowledge;
typedef struct sx_outbox sx_outbox;
typedef struct sx_timers sx_timers;

/* Where a fact came from (sx_fact.source). The game may use other values. */
#define SX_SOURCE_OWN   0   /* seen by the character itself */
#define SX_SOURCE_HEARD 1
#define SX_SOURCE_TOLD  2

/* What to drop when a full knowledge table learns something new. */
#define SX_EVICT_OLDEST  0  /* the fact seen longest ago; ties: the earlier slot */
#define SX_EVICT_WEAKEST 1  /* the smallest strength; ties: the older one */

/* Returned by sx_outbox_post: SX_POSTED when accepted, else why not. */
#define SX_POSTED           0
#define SX_REFUSED_FULL     1
#define SX_REFUSED_COOLDOWN 2

/* Rules of sx_route. */
#define SX_ROUTE_NEAREST  0 /* the arg nearest candidates */
#define SX_ROUTE_IN_RANGE 1 /* all within distance arg (<=) */
#define SX_ROUTE_ALL      2 /* every candidate (arg is ignored) */
#define SX_ROUTE_TO       3 /* the candidate with id arg, if present */
#define SX_ROUTE_CLOSER   4 /* Knorke: all strictly closer than arg (<) */

/* Distance measures of sx_route (dx, dy are per axis, after the divisor). */
#define SX_METRIC_EUCLID    0 /* dx*dx + dy*dy (a squared distance) */
#define SX_METRIC_MANHATTAN 1 /* |dx| + |dy| */
#define SX_METRIC_CHEBYSHEV 2 /* max(|dx|, |dy|) */
#define SX_METRIC_HEX       3 /* (|dx| + |dy| + |dx + dy|) / 2, truncating */

/* Sine tables (256 = full turn of a heading). */
#define SX_SINE_FINE   0    /* 65536 = 1.0; 64 steps per quarter turn */
#define SX_SINE_COARSE 1    /* 256 = 1.0; 16 steps per quarter turn */

/* One thing a character knows: subject, kind (both the game's numbers) and
 * where and when it was seen. At most one fact per (subject, kind). */
typedef struct sx_fact {
	uint32_t subject;
	uint32_t kind;
	int32_t pos[3];
	uint32_t seen_at;
	uint32_t strength;          /* how sure or how important; see SX_EVICT_WEAKEST */
	uint32_t data;              /* a number the game may attach */
	uint8_t source;             /* SX_SOURCE_* */
} sx_fact;

/* A fact on its way from one character to another. */
typedef struct sx_message {
	uint32_t kind;
	uint32_t subject;
	int32_t pos[3];
	uint32_t seen_at;
	uint32_t strength;
	uint32_t data;
	uint32_t sender;            /* the game's id of the sender */
	uint8_t keep_if_sender_gone; /* 1: sx_outbox_sender_gone keeps it */
} sx_message;

/* Whether a chase still gets closer. Start zeroed, then sx_progress_start. */
typedef struct sx_progress {
	int32_t best;               /* smallest value reached so far */
	uint32_t since;             /* time that value was reached */
	uint8_t started;
} sx_progress;

/* A timer for "every N ticks". Start zeroed (counts as due). */
typedef struct sx_interval {
	uint32_t last;
	uint8_t started;
} sx_interval;

/* A value with levels (alarm, suspicion). Start zeroed; read it with
 * sx_alertness_value and sx_alertness_level, change it only through the
 * functions. */
typedef struct sx_alertness {
	uint32_t value;
	uint32_t last;              /* time of the last decay */
	uint32_t last_stimulus;
	uint8_t level;
} sx_alertness;

/* How an alertness behaves. Level n is reached when the value is at least
 * thresholds[n - 1]; it is left again when the value falls below that minus
 * hysteresis. The value goes up with stimuli (capped at max) and falls by
 * decay_per_tick per step, one step every decay_every ticks, the first step
 * decay_every ticks after the hold (hold ticks after the last stimulus) is
 * over. count is the number of used thresholds (at most 8; more count as 8).
 * decay_every (version 17, not in sagax.h): 0 and 1 are every tick, as in
 * Sagax; e.g. hold 204 and decay_every 4 lose the first point 208 ticks after
 * the last stimulus and one more every 4 ticks. Steps count from the end of
 * the hold, so how often sx_alertness_update is called does not matter. */
typedef struct sx_alert_config {
	uint32_t max;
	uint32_t decay_per_tick;
	uint32_t hold;
	uint32_t hysteresis;
	uint32_t count;
	uint32_t thresholds[8];
	uint32_t decay_every;
} sx_alert_config;

/* A candidate for sx_route. */
typedef struct sx_nearby {
	uint32_t id;
	int32_t x, y;
} sx_nearby;

/* Where an agent looks around a centre (see sx_points_around). count is the
 * number of used entries of offsets and distances, at most 8. */
typedef struct sx_point_pattern {
	int32_t heading_step;       /* heading between neighbouring agents (256 = full turn) */
	int32_t first_distance;     /* distance of step 0 from the centre */
	uint32_t count;
	int32_t offsets[8];         /* turn of each later step */
	int32_t distances[8];       /* distance of each later step */
	uint32_t sine;              /* SX_SINE_*; the distances are in its units */
	int32_t min_x, min_y, max_x, max_y;  /* points are clamped to this box */
} sx_point_pattern;

/* -- knowledge: a bounded table of facts, in insertion order -- */

/* Null if capacity is 0 or evict is not SX_EVICT_*. The whole capacity is
 * reserved at once. */
sx_knowledge *sx_knowledge_new(uint32_t capacity, uint32_t evict);
void sx_knowledge_free(sx_knowledge *k);
/* Store fact (a known subject and kind is replaced, whatever its time). A
 * new one is added; if the table is full, the one chosen by the eviction rule
 * is dropped, measured at now. Returns how many facts were dropped (0 or 1;
 * a dropped one goes to *evicted, which may be null). */
int32_t sx_knowledge_learn(sx_knowledge *k, uint32_t now, const sx_fact *fact,
                           sx_fact *evicted);
/* Like learn, but a known fact is only replaced if fact is at least as fresh
 * (age at now no larger). Returns as learn. */
int32_t sx_knowledge_merge(sx_knowledge *k, uint32_t now, const sx_fact *fact,
                           sx_fact *evicted);
/* learn and merge for the fact a message tells, with the given source. */
int32_t sx_knowledge_learn_message(sx_knowledge *k, uint32_t now, const sx_message *msg,
                                   uint8_t source, sx_fact *evicted);
int32_t sx_knowledge_merge_message(sx_knowledge *k, uint32_t now, const sx_message *msg,
                                   uint8_t source, sx_fact *evicted);
/* Renew the time of a fact. Each of these returns 1, or 0 if unknown. */
int32_t sx_knowledge_touch(sx_knowledge *k, uint32_t subject, uint32_t kind, uint32_t now);
int32_t sx_knowledge_set_pos(sx_knowledge *k, uint32_t subject, uint32_t kind, int32_t x,
                             int32_t y, int32_t z);
int32_t sx_knowledge_set_data(sx_knowledge *k, uint32_t subject, uint32_t kind, uint32_t data);
int32_t sx_knowledge_set_strength(sx_knowledge *k, uint32_t subject, uint32_t kind,
                                  uint32_t strength);
/* Return 1 if it was there. */
int32_t sx_knowledge_remove(sx_knowledge *k, uint32_t subject, uint32_t kind);
/* Remove every fact about subject. Returns how many. */
int32_t sx_knowledge_remove_subject(sx_knowledge *k, uint32_t subject);
/* Fill *out. Return 1, or 0 if there is no such fact (null out:
 * SX_ERROR_ARGUMENT). */
int32_t sx_knowledge_get(sx_knowledge *k, uint32_t subject, uint32_t kind, sx_fact *out);
int32_t sx_knowledge_count(sx_knowledge *k);
/* Fill *out with the fact in slot index (0 .. count - 1). Return 1, or 0 if
 * there is none. */
int32_t sx_knowledge_at(sx_knowledge *k, uint32_t index, sx_fact *out);
/* Forget every fact at least max_age old. Returns how many were forgotten;
 * the facts, in slot order, go to removed (may be null), at most cap of them
 * (the rest are forgotten all the same). */
int32_t sx_knowledge_expire(sx_knowledge *k, uint32_t now, uint32_t max_age,
                            sx_fact *removed, uint32_t cap);
/* The same, but only for facts of this kind; the others stay. */
int32_t sx_knowledge_expire_kind(sx_knowledge *k, uint32_t now, uint32_t kind,
                                 uint32_t max_age, sx_fact *removed, uint32_t cap);
/* Forget everything. Returns 0. */
int32_t sx_knowledge_clear(sx_knowledge *k);

/* What learn, merge, their _message forms, the expire calls and the remove
 * calls did: one record per fact concerned. A full table sends EVICTED before
 * the ADDED of the new fact. */
#define SX_KNOWLEDGE_TRACE_ADDED   1   /* a new subject and kind was stored */
#define SX_KNOWLEDGE_TRACE_UPDATED 2   /* a known one was replaced by fact */
#define SX_KNOWLEDGE_TRACE_STALE   3   /* merge kept the stored one; fact is the refused one */
#define SX_KNOWLEDGE_TRACE_EVICTED 4   /* dropped by the eviction rule to make room */
#define SX_KNOWLEDGE_TRACE_EXPIRED 5   /* dropped by an expire call */
#define SX_KNOWLEDGE_TRACE_REMOVED 6   /* forgotten by a remove call */

typedef struct sx_knowledge_trace {
	uint32_t kind;              /* SX_KNOWLEDGE_TRACE_* */
	sx_fact fact;               /* the fact concerned */
} sx_knowledge_trace;

/* trace gets every record of the following calls on k, with context; NULL
 * turns it off (the default). trace must not call any function on k.
 * Returns 0. */
typedef void (*sx_knowledge_trace_fn)(void *context, const sx_knowledge_trace *trace);
int32_t sx_knowledge_set_trace(sx_knowledge *k, sx_knowledge_trace_fn trace, void *context);

/* -- outbox: messages in flight -- */

/* Null if capacity is 0. The whole capacity is reserved at once. */
sx_outbox *sx_outbox_new(uint32_t capacity);
void sx_outbox_free(sx_outbox *o);
/* Post msg at now; it is due delay ticks later. Refused (nothing stored) if
 * the outbox is full or the last accepted post was less than cooldown ago
 * (the first post never waits). Returns SX_POSTED, SX_REFUSED_FULL or
 * SX_REFUSED_COOLDOWN. */
int32_t sx_outbox_post(sx_outbox *o, uint32_t now, const sx_message *msg, uint32_t delay,
                       uint32_t cooldown);
/* Move the messages whose delay has passed into out, oldest post first, at
 * most cap of them (out may be null if cap is 0); the rest stay pending.
 * Returns how many were moved. The messages are plain data: change them (a
 * fresh pos, say) before routing. */
int32_t sx_outbox_due(sx_outbox *o, uint32_t now, sx_message *out, uint32_t cap);
/* The sender is gone: drop every pending message without keep_if_sender_gone.
 * Returns 0. */
int32_t sx_outbox_sender_gone(sx_outbox *o);
int32_t sx_outbox_pending(sx_outbox *o);
int32_t sx_outbox_clear(sx_outbox *o);

/* What post, due and sender_gone did: one record per message concerned.
 * (Sagax's 3, QUEUED, belongs to the inbox, which is not here.) */
#define SX_MESSAGE_TRACE_POSTED    1   /* at: when it becomes due */
#define SX_MESSAGE_TRACE_REFUSED   2   /* refused: SX_REFUSED_* */
#define SX_MESSAGE_TRACE_DROPPED   4   /* lost: a gone sender */
#define SX_MESSAGE_TRACE_DELIVERED 5   /* handed out by due */

typedef struct sx_message_trace {
	uint32_t kind;              /* SX_MESSAGE_TRACE_* */
	sx_message msg;             /* the message concerned */
	uint32_t at;                /* POSTED */
	uint32_t refused;           /* REFUSED */
} sx_message_trace;

/* trace gets every record of the following calls on the outbox, with
 * context; NULL turns it off (the default). trace must not call any function
 * on the same outbox. Returns 0. */
typedef void (*sx_message_trace_fn)(void *context, const sx_message_trace *trace);
int32_t sx_outbox_set_trace(sx_outbox *o, sx_message_trace_fn trace, void *context);

/* -- route: who gets a message -- */

/* Pick recipients among n candidates by the rule (SX_ROUTE_*), seen from
 * ox, oy: the ids go to out in the order given below and the count is
 * returned. out must have room for n ids. arg is k for SX_ROUTE_NEAREST (the
 * k nearest, nearest first, ties keep the earlier candidate first), the
 * distance r for SX_ROUTE_IN_RANGE and SX_ROUTE_CLOSER (candidate order; for
 * SX_METRIC_EUCLID the squared distance is compared with r * r; IN_RANGE
 * takes <=, CLOSER <), the id for SX_ROUTE_TO, and ignored for SX_ROUTE_ALL.
 * Distances are measured per axis as (dx / divisor, dy / divisor) with
 * truncating division (SX_METRIC_HEX then halves its sum, truncating); a
 * divisor <= 0 counts as 1. With n == 0 nothing is written and 0 is returned
 * (candidates and out may be null). Returns SX_ERROR_ARGUMENT for an unknown
 * rule or metric, a negative arg for NEAREST, or an arg outside
 * 0 .. 2^32 - 1 for TO. Allocates nothing. */
int32_t sx_route(uint32_t rule, int64_t arg, int32_t ox, int32_t oy,
                 const sx_nearby *candidates, uint32_t n, uint32_t metric, int32_t divisor,
                 uint32_t *out);

/* -- timers: ids that count as "on" for a while -- */

/* Null if capacity is 0. The whole capacity is reserved at once. */
sx_timers *sx_timers_new(uint32_t capacity);
void sx_timers_free(sx_timers *t);
/* Switch id on from now for duration ticks (a present id restarts). When
 * full, the timer with the least time left is replaced (ties: the earlier
 * slot). Returns 0. */
int32_t sx_timers_set(sx_timers *t, uint32_t id, uint32_t now, uint32_t duration);
/* Return 1 if id has time left. */
int32_t sx_timers_active(sx_timers *t, uint32_t id, uint32_t now);
/* Returns the time left of id (0 if none; a negative value is SX_ERROR_*). */
int64_t sx_timers_left(sx_timers *t, uint32_t id, uint32_t now);
/* Return 1 if id was there. */
int32_t sx_timers_remove(sx_timers *t, uint32_t id);
int32_t sx_timers_count(sx_timers *t);
int32_t sx_timers_clear(sx_timers *t);

/* What set did: one record per call. Fields that do not apply are 0. */
#define SX_TIMERS_TRACE_STARTED  1   /* id was new */
#define SX_TIMERS_TRACE_RENEWED  2   /* id was present and starts again */
#define SX_TIMERS_TRACE_REPLACED 3   /* full: old, with old_left ticks left, gave way to id */

typedef struct sx_timers_trace {
	uint32_t kind;              /* SX_TIMERS_TRACE_* */
	uint32_t id;
	uint32_t duration;
	uint32_t old;               /* REPLACED */
	uint32_t old_left;          /* REPLACED */
} sx_timers_trace;

/* trace gets every record of the following sx_timers_set calls on t, with
 * context; NULL turns it off (the default). trace must not call any function
 * on t. Returns 0. */
typedef void (*sx_timers_trace_fn)(void *context, const sx_timers_trace *trace);
int32_t sx_timers_set_trace(sx_timers *t, sx_timers_trace_fn trace, void *context);

/* -- progress, interval, alertness: value structs the game keeps -- */

/* Start measuring from value at now (lower is better, e.g. a distance). */
int32_t sx_progress_start(sx_progress *p, int32_t value, uint32_t now);
/* Call with the current value, once per check. Getting at least min_gain
 * below the best so far counts as progress: the mark is renewed and 1 is
 * returned, else 0 (also if not started). */
int32_t sx_progress_update(sx_progress *p, int32_t value, uint32_t now, int32_t min_gain);
/* Return 1 if started and there has been no progress for at least limit. */
int32_t sx_progress_stalled(sx_progress *p, uint32_t now, uint32_t limit);
/* Back to not started. Returns 0. */
int32_t sx_progress_reset(sx_progress *p);

/* Return 1 if never marked, or at least every has passed since the mark. */
int32_t sx_interval_due(sx_interval *i, uint32_t now, uint32_t every);
int32_t sx_interval_mark(sx_interval *i, uint32_t now);
/* Back to never marked. */
int32_t sx_interval_reset(sx_interval *i);

/* Let the value decay up to now (as sx_alertness_update does), add amount
 * (capped at cfg->max) and note the time of the stimulus. The level does not
 * change here; call sx_alertness_update for it. Returns 0. */
int32_t sx_alertness_stimulus(sx_alertness *a, uint32_t amount, uint32_t now,
                              const sx_alert_config *cfg);
/* Let the value decay up to now and find the level. It jumps straight to
 * the level the value reaches (no steps between). Returns 1 if the level
 * changed (the old and the new level go to levels[0] and levels[1]; levels
 * may be null, else it has room for 2), else 0. A level above cfg->count
 * is first cut back to cfg->count. Call it once per tick or whenever the
 * level is needed; the decay is by elapsed time. */
int32_t sx_alertness_update(sx_alertness *a, uint32_t now, const sx_alert_config *cfg,
                            int32_t *levels);
/* Returns the value (a negative value is SX_ERROR_*). */
int64_t sx_alertness_value(const sx_alertness *a);
/* The level as of the last update (0 .. cfg->count). */
int32_t sx_alertness_level(sx_alertness *a);

/* -- geometry: sine, points around a place, looking around -- */

/* Sine of a heading (256 = full turn; only the low 8 bits count): the fine
 * table scales to -65536 .. 65536, the coarse one to -256 .. 256. kind is
 * SX_SINE_*; any other value counts as SX_SINE_FINE. */
int32_t sx_sine(int32_t heading, uint32_t kind);
/* Point `step` of `agent` around cx, cy, cz, without random numbers: each
 * agent has its own heading (agent * heading_step); step 0 is first_distance
 * away along it, step n (1-based) turns by offsets[n-1] and goes
 * distances[n-1] out. z is kept; x and y are clamped to the pattern's box.
 * pattern null: the default (fine sine, heading_step 0x62, step 0 at 256,
 * three points at 5, 9 and 12 times 256 with turns 0, 0x20, -0x20, no
 * clamping). out: 3 integers. Returns 1, or 0 if step is past the last point;
 * SX_ERROR_ARGUMENT if pattern->count > 8 or pattern->sine is not
 * SX_SINE_*. */
int32_t sx_points_around(uint32_t agent, uint32_t step, int32_t cx, int32_t cy, int32_t cz,
                         const sx_point_pattern *pattern, int32_t *out);
/* Heading elapsed ticks into looking around from base: plus
 * offsets[elapsed / step_ticks], or plus nothing once past the end; result
 * 0 .. 255. offsets null (count is then ignored): look to one side, back, to
 * the other side and back (0, 32, 64, 32, 0, -32, -64, -32). A step_ticks of
 * 0 counts as 1. */
int32_t sx_sweep_heading(int32_t base, uint32_t elapsed, uint32_t step_ticks,
                         const int32_t *offsets, uint32_t count);

/* -- leash: how far a member strays from its group (since version 18) -- */

/* The middle of n places (3 integers each, x y z): the mean of each axis,
 * rounded down. Pass the others without the member itself. out: 3 integers.
 * Returns 1, or 0 for n == 0 (out untouched; places may then be null). */
int32_t sx_middle(const int32_t *places, uint32_t n, int32_t *out);
/* How far x, y is from the anchor ax, ay (the middle, or any place) in
 * percent of a leash of length: 0 at the anchor, 100 at the end of the leash,
 * more beyond, at most INT32_MAX; rounded down. length is in the units of the
 * positions, measured by metric (SX_METRIC_*; SX_METRIC_EUCLID gives the true
 * distance here, not its square). length 0: 0 at the anchor, INT32_MAX
 * elsewhere. Feed it to a consideration: one curve (e.g. SX_CURVE_INVERSE over
 * 50..100) then fits every leash length, and the game sets the length per
 * situation. Returns SX_ERROR_ARGUMENT for an unknown metric. */
int32_t sx_leash(int32_t ax, int32_t ay, int32_t x, int32_t y, uint32_t length, uint32_t metric);

/* -- shooting with a group (since version 19) -- */

/* The index of the first of n places (3 integers each, x y z) that stands
 * within margin of the line of fire from fx, fy to tx, ty (x and y only).
 * The line runs on past the target by beyond_percent of its length (a miss
 * flies on); behind the shooter is safe. Pass the places to protect, not the
 * target. Returns -1 if nobody stands in it or the two ends are the same,
 * SX_ERROR_ARGUMENT for places null with n > 0. */
int32_t sx_line_of_fire(int32_t fx, int32_t fy, int32_t tx, int32_t ty, const int32_t *places,
                        uint32_t n, uint32_t margin, uint32_t beyond_percent);
/* The group's common target among n candidates (ids[k] stands at
 * places[3k .. 3k+2]): current while it is still a candidate, so the target
 * does not change while the group moves; else the one nearest to ax, ay by
 * metric (SX_METRIC_*), the first on a tie. Id 0 means none and is skipped.
 * Returns the id, or 0 for no candidate or an unknown metric. */
uint32_t sx_focus(int32_t ax, int32_t ay, const uint32_t *ids, const int32_t *places, uint32_t n,
                  uint32_t current, uint32_t metric);

/* -- moving as a group (since version 20) -- */

#define SX_PACE_ADVANCE  0 /* go on toward the goal */
#define SX_PACE_WAIT     1 /* ahead of the last member by more than spread: stay */
#define SX_PACE_CATCH_UP 2 /* farther than spread from the middle: go there first */

/* The pace of each of n members (places, 3 integers each, x y z; at most 64)
 * on the way to gx, gy, written to out[0 .. n-1] as SX_PACE_*. A member
 * farther than spread from the group's middle catches up; of the others, one
 * nearer to the goal than the rearmost (stragglers left out) by more than
 * spread waits; the rest advance. Lengths by metric (SX_METRIC_*, true
 * lengths also for SX_METRIC_EUCLID) over x and y. Returns how many do not
 * advance, SX_ERROR_ARGUMENT for null pointers with n > 0, n > 64 or an
 * unknown metric. */
int32_t sx_pace(int32_t gx, int32_t gy, const int32_t *places, uint32_t n, uint32_t spread,
                uint32_t metric, uint8_t *out);

/* -- rendezvous: meet, then start together (since version 18) -- */

/* Members (bit n = member n, at most 64) walk to their places and report
 * their arrival; sx_rendezvous_check says "go" once every member still
 * expected has arrived, or max_wait ticks after the FIRST arrival, whichever
 * comes first. Then it keeps that answer until sx_rendezvous_begin, so every
 * member reads it on the same tick. A limit on the whole walk is the game's
 * (a timer). A value struct the game keeps: start zeroed or with begin. */
typedef struct sx_rendezvous {
	uint64_t expected;          /* members still expected */
	uint64_t arrived;           /* expected members that have arrived */
	uint32_t first;             /* time of the first arrival, if has_first */
	uint32_t max_wait;
	uint8_t has_first;
	uint8_t went;               /* 0 waiting, else SX_GO_* */
} sx_rendezvous;                /* 32 bytes */

#define SX_GO_ALL_ARRIVED 1
#define SX_GO_TIMED_OUT   2

/* members are expected, none has arrived. Returns 0. */
int32_t sx_rendezvous_begin(sx_rendezvous *r, uint64_t members, uint32_t max_wait);
/* member is at its place. Returns 1, or 0 if it is not expected (also 64 and
 * above; nothing changes). */
int32_t sx_rendezvous_arrive(sx_rendezvous *r, uint32_t member, uint32_t now);
/* member drops out (gone, busy elsewhere): nobody waits for it. Returns 0. */
int32_t sx_rendezvous_leave(sx_rendezvous *r, uint32_t member);
/* 0 while waiting (always with no member expected), else SX_GO_*. */
int32_t sx_rendezvous_check(sx_rendezvous *r, uint32_t now);

#ifdef __cplusplus
}
#endif

#endif /* KNORKE_NAV_H */
