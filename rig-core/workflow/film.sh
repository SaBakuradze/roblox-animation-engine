#!/bin/bash
# film.sh name video [frames per second in the sheet]: keep a compressed copy and a contact sheet of a screen recording
mkdir -p videos
ffmpeg -v error -y -i "$2" -map 0:v:0 -vf "scale=1280:-2" -c:v libx264 -preset veryfast -crf 21 -pix_fmt yuv420p "videos/$1.mp4" &
ffmpeg -v error -y -i "$2" -vf "fps=${3:-1.25},scale=480:-2,tile=5x6" -frames:v 1 "videos/$1.png" & wait
