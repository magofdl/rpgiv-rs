**free
dcl-s total packed(10:0) inz(0);
dcl-s idx packed(10:0) inz(0);
idx = 2499;
if idx < 2500;
total = idx + 2;
else;
total = 1;
endif;
*inlr = *on;
return;
