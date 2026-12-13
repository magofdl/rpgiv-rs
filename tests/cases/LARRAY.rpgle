**free
dcl-s total packed(10:0) inz(0);
dcl-s idx packed(10:0) inz(0);
dcl-s nums packed(10:0) dim(3);
nums(2) = 55;
total = nums(2);
*inlr = *on;
return;
