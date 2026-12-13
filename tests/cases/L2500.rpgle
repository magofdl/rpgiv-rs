**free
dcl-s total packed(10:0) inz(0);
dcl-s idx packed(10:0) inz(0);
dow idx < 2500;
idx = idx + 1;
total = total + idx;
enddo;
*inlr = *on;
return;
