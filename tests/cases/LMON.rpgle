**free
dcl-s total packed(10:0) inz(0);
dcl-s idx packed(10:0) inz(0);
MONITOR;
TOTAL = 55;
ON-ERROR;
TOTAL = 1;
ENDMON;
*inlr = *on;
return;
