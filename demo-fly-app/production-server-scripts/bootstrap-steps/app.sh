#!/bin/sh

start_service app 'busybox httpd -f -p 0.0.0.0:8000 -h /usr/app/public'
