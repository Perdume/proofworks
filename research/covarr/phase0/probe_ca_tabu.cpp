// Probe D1a: Nurmela-style tabu search for CA(N; t, k, v). Usage: ./ca N t k v seconds seed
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
  deque<pair<int,int>> tabu; set<pair<int,int>> tabuS; ll moves=0, best=unc;
  auto T0=chrono::steady_clock::now(); double el=0;
  while(unc>0){ if((moves&255)==0){el=chrono::duration<double>(chrono::steady_clock::now()-T0).count(); if(el>lim)break;}
    int s,x; do{ s=rng()%sets.size(); x=rng()%P; }while(cnt[s][x]); // random uncovered t-tuple
    vector<int> val(t); for(int i=t-1,y=x;i>=0;i--){val[i]=y%v;y/=v;}
    ll bd=LLONG_MAX; vector<int> cand;
    for(int r=0;r<N;r++){ ll before=unc; vector<pair<int,int>> undo; bool tb=false;
      for(int i=0;i<t;i++){int c=sets[s][i]; if(A[r][c]!=val[i]){ if(tabuS.count({r,c}))tb=true; undo.push_back({c,A[r][c]}); setCell(r,c,val[i]);}}
      ll d=unc-before; for(int i=undo.size()-1;i>=0;i--) setCell(r,undo[i].first,undo[i].second);
      if(tb && unc+d>=best) continue; // aspiration: tabu allowed only if it beats best
      if(d<bd){bd=d;cand.clear();} if(d==bd)cand.push_back(r);}
    if(cand.empty()) continue; int r=cand[rng()%cand.size()];
    for(int i=0;i<t;i++){int c=sets[s][i]; if(A[r][c]!=val[i]){ setCell(r,c,val[i]); tabu.push_back({r,c}); tabuS.insert({r,c});
      if((int)tabu.size()>max(1,N*t/2)){tabuS.erase(tabu.front());tabu.pop_front();}}}
    moves++; best=min(best,unc); }
  el=chrono::duration<double>(chrono::steady_clock::now()-T0).count();
  // independent verification: recount coverage from scratch
  ll miss=0; for(auto&S:sets){ vector<char> seen(P,0); for(int r=0;r<N;r++){int y=0;for(int c:S)y=y*v+A[r][c];seen[y]=1;} for(char b:seen) miss+=!b; }
  printf("CA(N=%d;t=%d,k=%d,v=%d) %s moves=%lld time=%.2fs rate=%.0f moves/s rowEvals/s=%.0f verify_missing=%lld\n",
    N,t,k,v, unc==0?"FOUND":"FAIL", moves, el, moves/el, moves*(double)N/el, miss); fprintf(stdout,"  best_uncovered_seen=%lld\n",best);
  if(unc==0 && argc>7){ FILE*f=fopen(argv[7],"w"); for(auto&r:A){for(int x:r)fprintf(f,"%d",x);fprintf(f,"\n");} fclose(f);} }
