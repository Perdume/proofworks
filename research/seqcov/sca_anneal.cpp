// Simulated annealing for a sequence covering array SCA(N; 3, v): N permutations of v events
// covering every ordered triple of distinct events as a subsequence. Prints the array when the
// number of uncovered triples reaches 0. usage: sca_anneal N v seconds seed
#include <bits/stdc++.h>
using namespace std;
int N, V; vector<vector<int>> pos;            // pos[r][e] = position of event e in row r
vector<int> cnt;                               // cnt[(a*V+b)*V+c] = rows covering (a,b,c)
inline int id(int a,int b,int c){return (a*V+b)*V+c;}
int uncovered=0;
void addRow(int r,int s){                      // s = +1 add, -1 remove
  for(int a=0;a<V;a++)for(int b=0;b<V;b++)if(b!=a&&pos[r][a]<pos[r][b])for(int c=0;c<V;c++)
    if(c!=a&&c!=b&&pos[r][b]<pos[r][c]){int &x=cnt[id(a,b,c)]; if(s>0){if(x==0)uncovered--; x++;} else {x--; if(x==0)uncovered++;}}
}
int main(int argc,char**argv){
  N=atoi(argv[1]);V=atoi(argv[2]);double secs=atof(argv[3]);mt19937_64 rng(atoll(argv[4]));
  pos.assign(N,vector<int>(V));cnt.assign(V*V*V,0);
  for(int a=0;a<V;a++)for(int b=0;b<V;b++)for(int c=0;c<V;c++)if(a!=b&&b!=c&&a!=c)uncovered++;
  for(int r=0;r<N;r++){vector<int>p(V);iota(p.begin(),p.end(),0);shuffle(p.begin(),p.end(),rng);for(int i=0;i<V;i++)pos[r][p[i]]=i;addRow(r,1);}
  auto t0=chrono::steady_clock::now();double T=2.0;long it=0;int best=uncovered;
  while(true){
    if((it&1023)==0){double el=chrono::duration<double>(chrono::steady_clock::now()-t0).count(); if(el>secs)break; T=2.0*pow(0.002,el/secs);}
    it++;
    int r=rng()%N; int i=rng()%V,j=rng()%V; if(i==j)continue;
    // move: event at position i is moved to position j (insertion)
    vector<int> old=pos[r]; vector<int> row(V); for(int e=0;e<V;e++)row[pos[r][e]]=e;
    int e=row[i]; row.erase(row.begin()+i); row.insert(row.begin()+j,e);
    int before=uncovered; addRow(r,-1); for(int k=0;k<V;k++)pos[r][row[k]]=k; addRow(r,1);
    int d=uncovered-before;
    if(d<=0||exp(-d/T)>(rng()%1000000)/1e6){ if(uncovered<best){best=uncovered;} if(uncovered==0)break; }
    else { addRow(r,-1); pos[r]=old; addRow(r,1); }
  }
  printf("N=%d v=%d uncovered=%d best=%d iters=%ld\n",N,V,uncovered,best,it);
  if(uncovered==0) for(int r=0;r<N;r++){vector<int>row(V);for(int e=0;e<V;e++)row[pos[r][e]]=e;for(int k=0;k<V;k++)printf("%d%c",row[k],k+1<V?' ':'\n');}
}
