// Probe D2: Kauers-Moosbauer flip-graph random walk for n x n matrix multiplication over F2.
// Usage: ./flip n seconds plateau seed   (starts from the standard rank-n^3 scheme)
#include <bits/stdc++.h>
using namespace std; typedef array<uint32_t,3> Term; int n; vector<Term> S;
bool verify(const vector<Term>& s){ int m=n*n; // sum_terms a_p b_q c_r == T[p][q][r] (mod 2)
  for(int p=0;p<m;p++)for(int q=0;q<m;q++)for(int r=0;r<m;r++){ int par=0;
    for(auto&t:s) par^=((t[0]>>p)&(t[1]>>q)&(t[2]>>r)&1);
    int i=p/n,j=p%n,j2=q/n,k=q%n,k2=r/n,i2=r%n; if(par!=(j==j2&&k==k2&&i==i2)) return false; } return true; }
int main(int argc,char**argv){ n=atoi(argv[1]); double lim=atof(argv[2]); long plateau=atol(argv[3]); mt19937 rng(atoi(argv[4]));
  for(int i=0;i<n;i++)for(int j=0;j<n;j++)for(int k=0;k<n;k++) S.push_back({1u<<(i*n+j),1u<<(j*n+k),1u<<(k*n+i)});
  size_t best=S.size(); vector<Term> bestS=S; long flips=0, sinceImp=0, plus=0; auto T0=chrono::steady_clock::now(); double el=0, tBest=0;
  vector<int> cand; cand.reserve(64);
  while(true){ if((flips&65535)==0){ el=chrono::duration<double>(chrono::steady_clock::now()-T0).count(); if(el>lim)break; }
    int x=rng()%S.size(), m=rng()%3; cand.clear();
    for(int y=0;y<(int)S.size();y++) if(y!=x && S[y][m]==S[x][m]) cand.push_back(y);
    if(cand.empty()){ if(++sinceImp>plateau && S.size()<best+2){ // plus transition: rank +1 to escape plateau
        int y=rng()%S.size(); if(y==x||S[x][0]==S[y][0]) continue; Term a=S[x],b=S[y];
        S[x]={a[0]^b[0],a[1],a[2]}; S.push_back({b[0],a[1],a[2]}); S[y]=b; plus++; sinceImp=0; } continue; }
    int y=cand[rng()%cand.size()], m1=(m+1)%3, m2=(m+2)%3;
    S[x][m2]^=S[y][m2]; S[y][m1]^=S[x][m1]; flips++; sinceImp++; // a(x)b_x(x)c_x + a(x)b_y(x)c_y identity
    for(int z: {max(x,y),min(x,y)}) if(!S[z][0]||!S[z][1]||!S[z][2]){ S[z]=S.back(); S.pop_back(); } // reduction
    if(S.size()<best){ best=S.size(); bestS=S; tBest=chrono::duration<double>(chrono::steady_clock::now()-T0).count(); sinceImp=0;
      printf("  rank %zu at %.2fs after %ld flips\n",best,tBest,flips); fflush(stdout);} }
  printf("n=%d best_rank=%zu (t=%.2fs) flips=%ld rate=%.2fM flips/s plus=%ld verify=%s\n",n,best,tBest,flips,flips/el/1e6,plus,verify(bestS)?"OK":"BAD"); }
