/*
** Real-SQLite oracle for crates/floatproof/src/sqlite.rs (SQLITE.md §7).
** Compiled together with the pinned amalgamation (run.sh):
**
**   cc -O2 -DSQLITE_AMALGAMATION_PATH='"…/sqlite3.c"' harness.c -lm
**
** so that the static functions (sqlite3AtoF, sqlite3_snprintf's %!.17g path)
** are reachable; every mode also goes through SQL (CAST) on a share of the
** inputs and checks that both agree.
**
**   harness lines            stdin: "R <hex bits>" -> CAST(x AS TEXT)
**                                   "P <text>"     -> CAST(text AS REAL) bits, rc
**   harness render N SEED    N random finite bit patterns: FNV-1a of the
**                            texts, round-trip failures, SQL agreement
**   harness parse N SEED     N random "<d>e<p>" strings: FNV-1a of the bits,
**                            disagreements with strtod (glibc, correctly rounded)
*/
#include SQLITE_AMALGAMATION_PATH
#include <stdio.h>
#include <stdlib.h>
#include <string.h>

static sqlite3 *db;
static sqlite3_stmt *stText, *stReal;

static u64 xs(u64 *s){ *s ^= *s<<13; *s ^= *s>>7; *s ^= *s<<17; return *s; }
static u64 fnv(u64 h, const char *z, int n){
  for(int i=0;i<n;i++){ h ^= (unsigned char)z[i]; h *= 0x100000001b3ULL; }
  return h;
}
static const char *sqlText(double x){
  sqlite3_bind_double(stText,1,x);
  if( sqlite3_step(stText)!=SQLITE_ROW ){ fprintf(stderr,"step\n"); exit(3); }
  return (const char*)sqlite3_column_text(stText,0);
}
static u64 sqlReal(const char *z){
  double r; u64 b;
  sqlite3_bind_text(stReal,1,z,-1,SQLITE_TRANSIENT);
  if( sqlite3_step(stReal)!=SQLITE_ROW ){ fprintf(stderr,"step\n"); exit(3); }
  r = sqlite3_column_double(stReal,0);
  sqlite3_reset(stReal);
  memcpy(&b,&r,8);
  return b;
}
static int fin(u64 b){ return ((b>>52)&0x7ff)!=0x7ff; }

int main(int argc, char **argv){
  if( argc<2 ){ fprintf(stderr,"usage: harness lines|render N SEED|parse N SEED\n"); return 2; }
  if( sqlite3_open(":memory:",&db) ) return 3;
  sqlite3_prepare_v2(db,"SELECT CAST(?1 AS TEXT)",-1,&stText,0);
  sqlite3_prepare_v2(db,"SELECT CAST(?1 AS REAL)",-1,&stReal,0);
  if( strcmp(argv[1],"version")==0 ){
    printf("%s %s\n", sqlite3_libversion(), sqlite3_sourceid());
    return 0;
  }
  if( strcmp(argv[1],"lines")==0 ){
    char line[512];
    long bad = 0;
    while( fgets(line,sizeof line,stdin) ){
      size_t n = strlen(line);
      while( n && (line[n-1]=='\n' || line[n-1]=='\r') ) line[--n] = 0;
      if( line[0]=='R' ){
        u64 b = strtoull(line+2,0,16); double x; char buf[64];
        memcpy(&x,&b,8);
        const char *t = sqlText(x);
        sqlite3_snprintf(sizeof buf, buf, "%!.17g", x);
        if( t==0 ){
          /* sqlite3_bind_double() stores NaN as NULL. */
          if( x==x ) bad++;
          t = "NULL";
        }else if( strcmp(t,buf)!=0 ){
          bad++;
        }
        printf("%s\n", t);
        sqlite3_reset(stText);
      }else if( line[0]=='P' ){
        double r; u64 b, c; int rc = sqlite3AtoF(line+2,&r);
        memcpy(&b,&r,8);
        c = sqlReal(line+2);
        if( b!=c ) bad++;
        printf("%016llx %d\n", (unsigned long long)c, rc);
      }
    }
    fflush(stdout);
    if( bad ){ fprintf(stderr,"harness: %ld lines where SQL and the internal call differ\n", bad); return 1; }
    return 0;
  }
  if( argc<4 ) return 2;
  long N = atol(argv[2]);
  u64 seed = strtoull(argv[3],0,10), h = 0xcbf29ce484222325ULL;
  long fails = 0, negzero = 0, sqlChecked = 0, sqlBad = 0, done = 0;
  if( strcmp(argv[1],"render")==0 ){
    char buf[64];
    for(long i=0; done<N; i++){
      u64 b = xs(&seed); double x, y; u64 by;
      if( !fin(b) ) continue;
      done++;
      memcpy(&x,&b,8);
      sqlite3_snprintf(sizeof buf, buf, "%!.17g", x);
      h = fnv(h, buf, (int)strlen(buf)); h = fnv(h, "\n", 1);
      sqlite3AtoF(buf,&y); memcpy(&by,&y,8);
      if( by!=b ){ if( b==0x8000000000000000ULL && by==0 ) negzero++; else fails++; }
      if( (done & 255)==0 ){
        const char *t = sqlText(x); sqlChecked++;
        if( strcmp(t,buf)!=0 || sqlReal(t)!=by ) sqlBad++;
        sqlite3_reset(stText);
      }
    }
    printf("render n=%ld fnv=%016llx roundtrip_failures=%ld negzero=%ld sql_checked=%ld sql_disagree=%ld\n",
           N, (unsigned long long)h, fails, negzero, sqlChecked, sqlBad);
    return (fails || sqlBad) ? 1 : 0;
  }
  if( strcmp(argv[1],"parse")==0 ){
    static const u64 p10[20] = {1ULL,10ULL,100ULL,1000ULL,10000ULL,100000ULL,1000000ULL,10000000ULL,
      100000000ULL,1000000000ULL,10000000000ULL,100000000000ULL,1000000000000ULL,10000000000000ULL,
      100000000000000ULL,1000000000000000ULL,10000000000000000ULL,100000000000000000ULL,
      1000000000000000000ULL,10000000000000000000ULL};
    char buf[64];
    for(long i=0;i<N;i++){
      u64 r = xs(&seed);
      int k = 1 + (int)(r % 19);
      u64 d = xs(&seed) % p10[k];
      int e = (int)(xs(&seed) % 700) - 360;
      double x, s; u64 bx, bs;
      snprintf(buf, sizeof buf, "%llue%d", (unsigned long long)d, e);
      sqlite3AtoF(buf,&x); memcpy(&bx,&x,8);
      h = fnv(h, (const char*)&bx, 8);
      s = strtod(buf,0); memcpy(&bs,&s,8);
      if( bs!=bx ) fails++;
      if( (i & 255)==0 ){ sqlChecked++; if( sqlReal(buf)!=bx ) sqlBad++; }
    }
    printf("parse n=%ld fnv=%016llx strtod_disagree=%ld sql_checked=%ld sql_disagree=%ld\n",
           N, (unsigned long long)h, fails, sqlChecked, sqlBad);
    return sqlBad ? 1 : 0;
  }
  return 2;
}
