// Probe D1b: simulated annealing (single-cell moves) for CA(N; t,k,v), then patch rows for leftovers.
// Usage: T0=1.5 COOL=0.9995 ./ca_sa N t k v seconds seed [out.txt]
#include <bits/stdc++.h>
using namespace std; typedef long long ll;
int N,t,k,v; vector<vector<int>> A, sets, colSets; vector<vector<int>> cnt; ll unc=0;
int tupIdx(int r,int s){int x=0;for(int c:sets[s])x=x*v+A[r][c];return x;}
void setCell(int r,int c,int val){ // incremental update of coverage counts
  for(int s:colSets[c]){int o=tupIdx(r,s); if(--cnt[s][o]==0)unc++;}
  A[r][c]=val; for(int s:colSets[c]){int n=tupIdx(r,s); if(cnt[s][n]++==0)unc--;}}
int main(int argc,char**argv){N=atoi(argv[1]);t=atoi(argv[2]);k=atoi(argv[3]);v=atoi(argv[4]);
  double lim=atof(argv[5]); mt19937 rng(atoi(argv[6])); int P=1; for(int i=0;i<t;i++)P*=v;
  vector<int> cur(t); function<void(int,int)> gen=[&](int st,int d){ if(d==t){sets.push_back(cur);return;}
    for(int c=st;c<k;c++){cur[d]=c;gen(c+1,d+1);} }; gen(0,0);
  colSets.assign(k,{}); for(int s=0;s<(int)sets.size();s++) for(int c:sets[s]) colSets[c].push_back(s);
  A.assign(N,vector<int>(k)); for(auto&r:A)for(auto&x:r)x=rng()%v;
  cnt.assign(sets.size(),vector<int>(P,0)); unc=(ll)sets.size()*P;
  for(int r=0;r<N;r++)for(int s=0;s<(int)sets.size();s++) if(cnt[s][tupIdx(r,s)]++==0)unc--;
  ll moves=0,best=unc; double T=atof(getenv("T0")), cool=atof(getenv("COOL")); uniform_real_distribution<double> U(0,1);
  auto T0=chrono::steady_clock::now(); double el=0;
  while(unc>0){ if((moves&4095)==0){el=chrono::duration<double>(chrono::steady_clock::now()-T0).count(); if(el>lim)break; T*=cool; if(T<0.02)T=0.02;}
    int s,x; do{ s=rng()%sets.size(); x=rng()%P; }while(cnt[s][x]);
    int i=rng()%t, c=sets[s][i]; int val=(x/(int)pow(v,t-1-i))%v; int r=rng()%N; // put needed symbol into a random row
    if(A[r][c]==val){moves++;continue;} int old=A[r][c]; ll b=unc; setCell(r,c,val); ll d=unc-b;
    if(d>0 && U(rng)>=exp(-d/T)) setCell(r,c,old); moves++; best=min(best,unc);}
  el=chrono::duration<double>(chrono::steady_clock::now()-T0).count();
  // independent verification: recount coverage from scratch
  ll miss=0; for(auto&S:sets){ vector<char> seen(P,0); for(int r=0;r<N;r++){int y=0;for(int c:S)y=y*v+A[r][c];seen[y]=1;} for(char b:seen) miss+=!b; }
  printf("CA(N=%d;t=%d,k=%d,v=%d) %s moves=%lld time=%.2fs rate=%.0f moves/s verify_missing=%lld\n",
    N,t,k,v, unc==0?"FOUND":"FAIL", moves, el, moves/el, miss); fprintf(stdout,"  best_uncovered_seen=%lld\n",best);
  vector<vector<int>> patch; // greedy rows ('-1' = don't care) covering leftover tuples -> valid CA(N+|patch|)
  for(int s=0;s<(int)sets.size();s++) for(int x=0;x<P;x++) if(!cnt[s][x]){ bool ok=false;
    for(auto&p:patch){ bool fit=true; for(int i=0,y=x;i<t;i++){int c=sets[s][t-1-i],w=y%v;y/=v; if(p[c]!=-1&&p[c]!=w)fit=false;}
      if(fit){ for(int i=0,y=x;i<t;i++){p[sets[s][t-1-i]]=y%v;y/=v;} ok=true; break; } }
    if(!ok){ patch.push_back(vector<int>(k,-1)); auto&p=patch.back(); for(int i=0,y=x;i<t;i++){p[sets[s][t-1-i]]=y%v;y/=v;} } }
  printf("  completed_size=%d (SA rows %d + patch rows %zu)\n", N+(int)patch.size(), N, patch.size());
  if(unc==0 && argc>7){ FILE*f=fopen(argv[7],"w"); for(auto&r:A){for(int x:r)fprintf(f,"%d",x);fprintf(f,"\n");} fclose(f);} }
