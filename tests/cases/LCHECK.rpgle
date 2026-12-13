**free
dcl-s total packed(10:0) inz(0);
dcl-s idx packed(10:0) inz(0);
total = %check('0123456789':'12X') + 52;
*inlr = *on;
return;
