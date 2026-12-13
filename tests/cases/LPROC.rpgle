**free
dcl-s total packed(10:0) inz(0);
dcl-s idx packed(10:0) inz(0);
total = twice(27) + 1;
*inlr = *on;
return;
dcl-proc twice;
dcl-pi *n packed(10:0);
n packed(10:0) value;
end-pi;
return n * 2;
end-proc;
