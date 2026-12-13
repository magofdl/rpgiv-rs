**free
dcl-s item char(4);
dcl-s cost packed(7:2);
dcl-s fee packed(3:2);
read stock;
dow not %eof(stock);
  callp rate(item);
  cost = cost + fee;
  write invoice;
  read stock;
enddo;
callp send(%ctx('channel') : %date());
