// Cube generator for the SCA(9; 3, v) search (research/seqcov/README.md).
// Enumerates the first K columns of "is event b after event 0 in row r"
// (rows 1..R; row 0 is the identity) under necessary conditions of an
// SCA(R+1; 3, v): column weights (with row 0) in [WLO, WHI], every two
// columns meet in >= 2 rows (row 0 counts), miss together in >= 2 rows, and
// are incomparable; rows lex nondecreasing (matches sca_cnf.py --lexdir asc).
// FORCE: bit mask of rows whose bit must be 1 in every column.
//   cube_gen K R WLO WHI FORCE        counts per depth
//   cube_gen K R WLO WHI FORCE p      prints cubes: per column, +-(r) for rows 1..R
// Count matrices M (rows 1..8, columns 1..k) = "is b after element 0 in row r"
// meeting the necessary conditions of an SCA(9;3,v) with row 0 = identity
// and rows 1..8 lex-nondecreasing on the column order 1..k.
#include <cstdio>
#include <cstdlib>
#include <vector>
int K, R=8; int MASK=0xff; int WLO=3, WHI=6; int FORCE=0; int PRINT=0;
std::vector<int> cols; // 8-bit masks (rows 1..8), bit r-1
long long cnt[16];
static inline int pc(int x){return __builtin_popcount(x);}
bool ok(int u, int c){
  // weights incl row0 (=1): 1+pc in [3,6]
  // |u&c| incl row0 >=2 -> pc(u&c)>=1 ; |~u&~c| >=2 among rows1..8 ; incomparable among rows 1..8
  if (pc(u&c) < 1) return false;
  if (pc((~u)&(~c)&MASK) < 2) return false;
  if ((u & ~c & MASK)==0 || (c & ~u & MASK)==0) return false;
  return true;
}
// ties: tie mask over consecutive row pairs (r,r+1) still equal on prefix: bit r (0..6)
void rec(int j, int ties){
  cnt[j]++;
  if (j==K){ if(PRINT){ for(int c=0;c<K;c++) for(int r=0;r<R;r++) printf("%d ", ((cols[c]>>r)&1)?(r+1):-(r+1)); printf("\n");} return; }
  for (int u=0; u<(1<<R); u++){
    if (FORCE && (u & FORCE)!=FORCE) continue; int w=1+pc(u); if (w<WLO||w>WHI) continue;
    // lex: for tied consecutive rows r,r+1 need bit r <= bit r+1
    bool good=true;
    for (int r=0;r<R-1;r++) if ((ties>>r)&1){ if (((u>>r)&1) > ((u>>(r+1))&1)) {good=false;break;} }
    if(!good) continue;
    for (int c: cols) if(!ok(u,c)){good=false;break;}
    if(!good) continue;
    int nt=0; for(int r=0;r<R-1;r++) if(((ties>>r)&1) && (((u>>r)&1)==((u>>(r+1))&1))) nt|=1<<r;
    cols.push_back(u); rec(j+1,nt); cols.pop_back();
  }
}
int main(int argc,char**argv){K=atoi(argv[1]); R=atoi(argv[2]); MASK=(1<<R)-1; WLO=atoi(argv[3]); WHI=atoi(argv[4]); FORCE=atoi(argv[5]); PRINT=argc>6; rec(0,(1<<(R-1))-1); if(!PRINT) for(int j=0;j<=K;j++) printf("k=%d count=%lld\n",j,cnt[j]);}
