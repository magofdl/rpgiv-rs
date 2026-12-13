**free
dcl-s total packed(10:0) inz(0);
dcl-s idx packed(10:0) inz(0);
TOTAL = 2499;
TOTAL = TOTAL + 2;
IF TOTAL = 2500;
TOTAL = 1;
ENDIF;
*inlr = *on;
return;
