#include <stdio.h>
#include <stdlib.h>
#include <string.h>
#include <errno.h>
int main(void){
  char line[256];
  FILE*f=fopen("cases.txt","r");
  while(fgets(line,sizeof line,f)){
    size_t n=strlen(line); if(n&&line[n-1]=='\n')line[n-1]=0;
    char *end; errno=0;
    long v0=strtol(line,&end,0); int ok0=(end!=line);
    char *e2; long v10=strtol(line,&e2,10); int ok10=(e2!=line);
    char b0[32],b10[32];
    if(ok0) sprintf(b0,"%ld",v0); else strcpy(b0,"ERR");
    if(ok10) sprintf(b10,"%ld",v10); else strcpy(b10,"ERR");
    printf("C\t\"%s\"\tstrtol0=%s\tstrtol10=%s\n",line,b0,b10);
  }
  return 0;
}
