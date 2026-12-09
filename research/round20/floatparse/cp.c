#include <stdio.h>
#include <stdlib.h>
#include <string.h>
int main(void){char ln[256];FILE*f=fopen("cases.txt","r");
while(fgets(ln,sizeof ln,f)){size_t n=strlen(ln);if(n&&ln[n-1]=='\n')ln[n-1]=0;
char*e;double v=strtod(ln,&e);int ok=(e!=ln);char b[64];if(ok)snprintf(b,sizeof b,"%g",v);else strcpy(b,"ERR");
printf("C\t\"%s\"\tstrtod=%s%s\n",ln,b,(ok&&*e)?" (+trailing)":"");}return 0;}
